//! Settings: every property of ours read, changed, sent and read back, against
//! a camera that keeps what it is told and gives it back as it got it.

mod common;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, TimeDelta, Utc};
use common::*;
use nocturne_onvif::{
    Clock, Device, Failure, Fields, NoAnswer, Op, Purpose, Step, Target, WAYS, Word, question,
    tree, xml,
};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use xml::Element;

const TT: &str = "http://www.onvif.org/ver10/schema";

/// What the camera holds: for each question the elements it answers with.
struct Shelf {
    lists: BTreeMap<Op, Vec<Element>>,
    clock_off: TimeDelta,
    made: u32,
}

fn element(text: &str) -> Element {
    xml::read(
        format!(
            "<x xmlns:tt=\"{TT}\" xmlns:tr2=\"http://www.onvif.org/ver20/media/wsdl\" \
             xmlns:v=\"urn:a-maker\">{text}</x>"
        )
        .as_bytes(),
    )
    .unwrap()
    .elements()
    .next()
    .unwrap()
    .clone()
}

fn recorded_all(name: &str, op: Op, entry: &str) -> Vec<Element> {
    let answer = tree(op, &recorded(name)).unwrap();
    answer.each(entry).cloned().collect()
}

/// The same element under another name, as a question and its answer have it.
fn renamed(element: &Element, name: &str) -> Element {
    let mut new = Element::new(TT, name).with_all(element.elements().cloned());
    for (name, value) in element.attributes() {
        new = new.with_attribute(name, value);
    }
    if element.elements().next().is_none() {
        new = new.with_text(element.text());
    }
    new
}

/// A question that names the parts of an object one by one, as that object:
/// the parts are in the schema's own namespace there.
fn gathered(body: &Element, name: &str) -> Element {
    Element::new(TT, name).with_all(body.elements().map(|part| renamed(part, part.name())))
}

impl Shelf {
    /// Objects that were recorded, and beside them the smallest the schema
    /// allows where nobody has published one.
    fn new() -> Shelf {
        let mut lists = BTreeMap::new();
        let mut put = |op: Op, all: Vec<Element>| drop(lists.insert(op, all));
        put(
            Op::GetVideoSources,
            vec![element(
                "<tt:VideoSources token=\"lens_1\"><tt:Framerate>25</tt:Framerate>\
             <tt:Resolution><tt:Width>1920</tt:Width><tt:Height>1080</tt:Height></tt:Resolution>\
             </tt:VideoSources>",
            )],
        );
        let profile = |token: &str, encoder: &str, width: u32, height: u32| {
            element(&format!(
                "<tr2:Profiles token=\"{token}\"><tr2:Name>{token}</tr2:Name><tr2:Configurations>\
                 <tr2:VideoSource token=\"VideoSourceToken\"><tt:Name>p</tt:Name>\
                 <tt:UseCount>2</tt:UseCount><tt:SourceToken>lens_1</tt:SourceToken>\
                 <tt:Bounds x=\"0\" y=\"0\" width=\"1920\" height=\"1080\"/></tr2:VideoSource>\
                 <tr2:VideoEncoder token=\"{encoder}\"><tt:Name>e</tt:Name><tt:UseCount>1</tt:UseCount>\
                 <tt:Encoding>H264</tt:Encoding><tt:Resolution><tt:Width>{width}</tt:Width>\
                 <tt:Height>{height}</tt:Height></tt:Resolution><tt:Quality>3</tt:Quality>\
                 </tr2:VideoEncoder></tr2:Configurations></tr2:Profiles>"
            ))
        };
        put(
            Op::GetProfiles2,
            vec![
                profile("p_main", "enc_main", 1920, 1080),
                profile("p_light", "enc_light", 640, 480),
            ],
        );
        let encoder = |token: &str, width: u32, height: u32, kbps: u32| {
            element(&format!(
                "<tr2:Configurations token=\"{token}\" GovLength=\"50\" Profile=\"High\" \
                 v:Smart=\"2\"><tt:Name>main one</tt:Name><tt:UseCount>1</tt:UseCount>\
                 <tt:Encoding>H264</tt:Encoding><tt:Resolution><tt:Width>{width}</tt:Width>\
                 <tt:Height>{height}</tt:Height></tt:Resolution>\
                 <tt:RateControl ConstantBitRate=\"false\"><tt:FrameRateLimit>25</tt:FrameRateLimit>\
                 <tt:BitrateLimit>{kbps}</tt:BitrateLimit></tt:RateControl>\
                 <tt:Multicast><tt:Address><tt:Type>IPv4</tt:Type><tt:IPv4Address>239.1.1.1\
                 </tt:IPv4Address></tt:Address><tt:Port>40000</tt:Port><tt:TTL>5</tt:TTL>\
                 <tt:AutoStart>false</tt:AutoStart></tt:Multicast><tt:Quality>3</tt:Quality>\
                 <v:Own a=\"1\"><v:Deep>x &amp; y</v:Deep></v:Own></tr2:Configurations>"
            ))
        };
        put(
            Op::GetVideoEncoderConfigurations2,
            vec![
                encoder("enc_main", 1920, 1080, 4096),
                encoder("enc_light", 640, 480, 512),
            ],
        );
        let options = |codec: &str, profiles: &str| {
            element(&format!(
                "<tr2:Options GovLengthRange=\"1 250\" FrameRatesSupported=\"25 12 5\" \
                 ProfilesSupported=\"{profiles}\" ConstantBitRateSupported=\"true\">\
                 <tt:Encoding>{codec}</tt:Encoding>\
                 <tt:QualityRange><tt:Min>0</tt:Min><tt:Max>5</tt:Max></tt:QualityRange>\
                 <tt:ResolutionsAvailable><tt:Width>1920</tt:Width><tt:Height>1080</tt:Height></tt:ResolutionsAvailable>\
                 <tt:ResolutionsAvailable><tt:Width>1280</tt:Width><tt:Height>720</tt:Height></tt:ResolutionsAvailable>\
                 <tt:ResolutionsAvailable><tt:Width>640</tt:Width><tt:Height>480</tt:Height></tt:ResolutionsAvailable>\
                 <tt:BitrateRange><tt:Min>32</tt:Min><tt:Max>16384</tt:Max></tt:BitrateRange></tr2:Options>"
            ))
        };
        put(
            Op::GetVideoEncoderConfigurationOptions2,
            vec![
                options("H264", "Baseline Main High"),
                options("H265", "Main"),
            ],
        );
        let mut pictures = recorded_all(
            "picture2",
            Op::GetVideoSourceConfigurations2,
            "Configurations",
        );
        pictures[0].set_attribute("token", "VideoSourceToken");
        // The recorded one turns the picture by itself; this one was told to.
        let rotate = pictures[0].at_mut("Extension/Rotate").unwrap();
        rotate.at_mut("Mode").unwrap().set_text("ON");
        rotate.insert_before(&[], Element::new(TT, "Degree").with_text("180"));
        put(Op::GetVideoSourceConfigurations2, pictures);
        put(
            Op::GetVideoSourceConfigurationOptions2,
            vec![element(
                "<tr2:Options><tt:Extension><tt:Rotate Reboot=\"true\" Mirror=\"true\"><tt:Mode>OFF</tt:Mode><tt:Mode>ON</tt:Mode>\
             <tt:Mode>AUTO</tt:Mode><tt:DegreeList><tt:Items>0</tt:Items><tt:Items>180</tt:Items>\
             </tt:DegreeList></tt:Rotate></tt:Extension></tr2:Options>",
            )],
        );
        put(
            Op::GetImagingSettings,
            vec![element(
                "<tt:ImagingSettings><tt:BacklightCompensation><tt:Mode>OFF</tt:Mode><tt:Level>2</tt:Level></tt:BacklightCompensation>\
             <tt:Brightness>128.00</tt:Brightness><tt:ColorSaturation>100</tt:ColorSaturation>\
             <tt:Contrast>128.00</tt:Contrast><tt:Exposure><tt:Mode>AUTO</tt:Mode><tt:Priority>FrameRate</tt:Priority>\
             <tt:Window bottom=\"1\" top=\"0\" right=\"1\" left=\"0\"/><tt:MinExposureTime>100</tt:MinExposureTime>\
             <tt:MaxExposureTime>40000</tt:MaxExposureTime><tt:MinGain>0</tt:MinGain><tt:MaxGain>50</tt:MaxGain>\
             </tt:Exposure><tt:Focus><tt:AutoFocusMode>AUTO</tt:AutoFocusMode></tt:Focus>\
             <tt:IrCutFilter>AUTO</tt:IrCutFilter><tt:Sharpness>40</tt:Sharpness>\
             <tt:WideDynamicRange><tt:Mode>OFF</tt:Mode><tt:Level>10</tt:Level></tt:WideDynamicRange>\
             <tt:Extension><tt:ImageStabilization><tt:Mode>OFF</tt:Mode></tt:ImageStabilization><tt:Extension>\
             <tt:IrCutFilterAutoAdjustment><tt:BoundaryType>ToOn</tt:BoundaryType><tt:ResponseTime>PT10S</tt:ResponseTime></tt:IrCutFilterAutoAdjustment>\
             <tt:IrCutFilterAutoAdjustment><tt:BoundaryType>ToOff</tt:BoundaryType><tt:ResponseTime>PT10S</tt:ResponseTime></tt:IrCutFilterAutoAdjustment>\
             <tt:Extension><tt:NoiseReduction><tt:Level>0.5</tt:Level></tt:NoiseReduction></tt:Extension></tt:Extension></tt:Extension>\
             </tt:ImagingSettings>",
            )],
        );
        let range = |name: &str, min: f64, max: f64| {
            format!("<tt:{name}><tt:Min>{min}</tt:Min><tt:Max>{max}</tt:Max></tt:{name}>")
        };
        put(
            Op::GetImagingOptions,
            vec![element(&format!(
                "<tt:ImagingOptions><tt:BacklightCompensation><tt:Mode>OFF</tt:Mode><tt:Mode>ON</tt:Mode>{}</tt:BacklightCompensation>\
             {}{}{}<tt:Exposure><tt:Mode>AUTO</tt:Mode><tt:Mode>MANUAL</tt:Mode>{}{}{}</tt:Exposure>\
             <tt:IrCutFilterModes>ON</tt:IrCutFilterModes><tt:IrCutFilterModes>OFF</tt:IrCutFilterModes>\
             <tt:IrCutFilterModes>AUTO</tt:IrCutFilterModes>{}\
             <tt:WideDynamicRange><tt:Mode>ON</tt:Mode><tt:Mode>OFF</tt:Mode>{}</tt:WideDynamicRange></tt:ImagingOptions>",
                range("Level", 0.0, 10.0),
                range("Brightness", 0.0, 255.0),
                range("ColorSaturation", 0.0, 100.0),
                range("Contrast", 0.0, 255.0),
                range("MinExposureTime", 30.0, 40000.0),
                range("MaxExposureTime", 30.0, 200000.0),
                range("MaxGain", 0.0, 100.0),
                range("Sharpness", 0.0, 100.0),
                range("Level", 0.0, 100.0),
            ))],
        );
        put(Op::GetOSDs2, recorded_all("osds", Op::GetOSDs, "OSDs"));
        put(
            Op::GetOSDOptions2,
            recorded_all("osd_options", Op::GetOSDOptions, "OSDOptions"),
        );
        put(
            Op::GetMasks,
            vec![element(
                "<tr2:Masks token=\"mask_1\"><tr2:ConfigurationToken>VideoSourceToken</tr2:ConfigurationToken>\
             <tr2:Polygon><tt:Point x=\"0.5\" y=\"0.5\"/><tt:Point x=\"1\" y=\"0.5\"/>\
             <tt:Point x=\"1\" y=\"0\"/><tt:Point x=\"0.5\" y=\"0\"/></tr2:Polygon>\
             <tr2:Type>Pixelated</tr2:Type><tr2:Enabled>true</tr2:Enabled></tr2:Masks>",
            )],
        );
        put(
            Op::GetMaskOptions,
            vec![element(
                "<tr2:Options RectangleOnly=\"true\" SingleColorOnly=\"true\"><tr2:MaxMasks>4</tr2:MaxMasks>\
             <tr2:MaxPoints>4</tr2:MaxPoints><tr2:Types>Color</tr2:Types></tr2:Options>",
            )],
        );
        put(
            Op::GetHostname,
            vec![element(
                "<tt:HostnameInformation><tt:FromDHCP>false</tt:FromDHCP><tt:Name>ipcam</tt:Name></tt:HostnameInformation>",
            )],
        );
        put(
            Op::GetNetworkInterfaces,
            vec![element(
                "<tt:NetworkInterfaces token=\"eth0\"><tt:Enabled>true</tt:Enabled><tt:Info><tt:Name>eth0</tt:Name>\
             <tt:HwAddress>00:00:5e:00:53:01</tt:HwAddress><tt:MTU>1500</tt:MTU></tt:Info>\
             <tt:IPv4><tt:Enabled>true</tt:Enabled><tt:Config><tt:Manual><tt:Address>192.0.2.14</tt:Address>\
             <tt:PrefixLength>24</tt:PrefixLength></tt:Manual><tt:DHCP>false</tt:DHCP></tt:Config></tt:IPv4></tt:NetworkInterfaces>",
            )],
        );
        put(
            Op::GetNetworkDefaultGateway,
            vec![element(
                "<tt:NetworkGateway><tt:IPv4Address>192.0.2.1</tt:IPv4Address></tt:NetworkGateway>",
            )],
        );
        put(
            Op::GetDNS,
            vec![element(
                "<tt:DNSInformation><tt:FromDHCP>false</tt:FromDHCP><tt:SearchDomain>campus.example</tt:SearchDomain>\
             <tt:DNSManual><tt:Type>IPv4</tt:Type><tt:IPv4Address>192.0.2.53</tt:IPv4Address></tt:DNSManual></tt:DNSInformation>",
            )],
        );
        put(
            Op::GetNetworkProtocols,
            recorded_all("protocols", Op::GetNetworkProtocols, "NetworkProtocols"),
        );
        put(
            Op::GetIPAddressFilter,
            vec![element(
                "<tt:IPAddressFilter><tt:Type>Deny</tt:Type></tt:IPAddressFilter>",
            )],
        );
        put(
            Op::GetDiscoveryMode,
            vec![element("<tt:DiscoveryMode>Discoverable</tt:DiscoveryMode>")],
        );
        put(
            Op::GetNTP,
            recorded_all("ntp", Op::GetNTP, "NTPInformation"),
        );
        put(
            Op::GetSystemDateAndTime,
            vec![element(
                "<tt:SystemDateAndTime><tt:DateTimeType>Manual</tt:DateTimeType><tt:DaylightSavings>false</tt:DaylightSavings>\
             <tt:TimeZone><tt:TZ>CET-1</tt:TZ></tt:TimeZone></tt:SystemDateAndTime>",
            )],
        );
        Shelf {
            lists,
            clock_off: TimeDelta::minutes(7),
            made: 0,
        }
    }

    fn only(&mut self, op: Op) -> &mut Element {
        &mut self.lists.get_mut(&op).unwrap()[0]
    }

    fn answer(&mut self, asked: &Asked) -> Option<Said> {
        let op = asked.op;
        let body = asked.body();
        let object = |name: &str, as_name: &str| renamed(body.child(name).unwrap(), as_name);
        let token = |element: &Element| element.attribute("token").unwrap_or("").to_owned();
        let mut said = Vec::new();
        match op {
            Op::SetOSD2
            | Op::SetMask
            | Op::SetVideoEncoderConfiguration2
            | Op::SetVideoSourceConfiguration2 => {
                let (list, name, as_name) = match op {
                    Op::SetOSD2 => (Op::GetOSDs2, "OSD", "OSDs"),
                    Op::SetMask => (Op::GetMasks, "Mask", "Masks"),
                    Op::SetVideoEncoderConfiguration2 => (
                        Op::GetVideoEncoderConfigurations2,
                        "Configuration",
                        "Configurations",
                    ),
                    _ => (
                        Op::GetVideoSourceConfigurations2,
                        "Configuration",
                        "Configurations",
                    ),
                };
                let new = object(name, as_name);
                let old = self.lists.get_mut(&list).unwrap();
                match old.iter_mut().find(|old| token(old) == token(&new)) {
                    Some(old) => *old = new,
                    None => return Some(Ok((400, fault("InvalidArgVal", "no such token")))),
                }
            }
            Op::CreateOSD2 | Op::CreateMask => {
                let (list, name, as_name, answer) = match op {
                    Op::CreateOSD2 => (Op::GetOSDs2, "OSD", "OSDs", "OSDToken"),
                    _ => (Op::GetMasks, "Mask", "Masks", "Token"),
                };
                self.made += 1;
                let mark = format!("made_{}", self.made);
                let mut new = object(name, as_name);
                new.set_attribute("token", mark.as_str());
                self.lists.get_mut(&list).unwrap().push(new);
                said.push(Element::new(TT, answer).with_text(mark));
            }
            Op::DeleteOSD2 | Op::DeleteMask => {
                let (list, name) = match op {
                    Op::DeleteOSD2 => (Op::GetOSDs2, "OSDToken"),
                    _ => (Op::GetMasks, "Token"),
                };
                let gone = body.said(name).unwrap().to_owned();
                self.lists
                    .get_mut(&list)
                    .unwrap()
                    .retain(|old| token(old) != gone);
            }
            Op::SetImagingSettings => {
                *self.only(Op::GetImagingSettings) = object("ImagingSettings", "ImagingSettings");
            }
            Op::SetHostname => {
                let name = body.said("Name").unwrap().to_owned();
                self.only(Op::GetHostname)
                    .at_mut("Name")
                    .unwrap()
                    .set_text(name);
            }
            Op::SetDNS => {
                *self.only(Op::GetDNS) = gathered(&body, "DNSInformation");
            }
            Op::SetNTP => {
                *self.only(Op::GetNTP) = gathered(&body, "NTPInformation");
            }
            Op::SetNetworkDefaultGateway => {
                *self.only(Op::GetNetworkDefaultGateway) = gathered(&body, "NetworkGateway");
            }
            Op::SetNetworkInterfaces => {
                let new = body.at("NetworkInterface/IPv4").unwrap().clone();
                let config = self
                    .only(Op::GetNetworkInterfaces)
                    .at_mut("IPv4/Config")
                    .unwrap();
                for name in ["Manual", "DHCP"] {
                    if new.child(name).is_some() {
                        config.remove(name);
                        for part in new.each(name) {
                            config.push(part.clone());
                        }
                    }
                }
                said.push(Element::new(TT, "RebootNeeded").with_text("true"));
            }
            Op::SetNetworkProtocols => {
                let all = body.each("NetworkProtocols").cloned().collect();
                self.lists.insert(Op::GetNetworkProtocols, all);
            }
            Op::SetIPAddressFilter => {
                *self.only(Op::GetIPAddressFilter) = object("IPAddressFilter", "IPAddressFilter");
            }
            Op::SetDiscoveryMode => {
                *self.only(Op::GetDiscoveryMode) = object("DiscoveryMode", "DiscoveryMode");
            }
            Op::SetSystemDateAndTime => {
                let told = self.only(Op::GetSystemDateAndTime);
                for (name, before) in [
                    ("DateTimeType", "DateTimeType"),
                    ("DaylightSavings", "DaylightSavings"),
                    ("TimeZone", "TimeZone"),
                ] {
                    if let Some(new) = body.child(name) {
                        told.remove(before);
                        told.push(renamed(new, name));
                    }
                }
                if let Some(now) = body.child("UTCDateTime") {
                    self.clock_off = moment(now) - asked.now;
                }
            }
            Op::GetSystemDateAndTime => {
                let now = asked.now + self.clock_off;
                let told = self.only(op).clone();
                let part = |name: &str, text: String| Element::new(TT, name).with_text(text);
                let now = Element::new(TT, "UTCDateTime")
                    .with(
                        Element::new(TT, "Time")
                            .with(part("Hour", now.format("%-H").to_string()))
                            .with(part("Minute", now.format("%-M").to_string()))
                            .with(part("Second", now.format("%-S").to_string())),
                    )
                    .with(
                        Element::new(TT, "Date")
                            .with(part("Year", now.format("%Y").to_string()))
                            .with(part("Month", now.format("%-m").to_string()))
                            .with(part("Day", now.format("%-d").to_string())),
                    );
                said.push(told.with(now));
            }
            _ => said.extend(self.lists.get(&op)?.iter().cloned()),
        }
        let inside: String = said.iter().map(xml::write).collect();
        let name = body.name();
        Some(Ok((
            200,
            message(&format!(
                "<r:{name}Response xmlns:r=\"urn:r\">{inside}</r:{name}Response>"
            )),
        )))
    }
}

fn moment(told: &Element) -> DateTime<Utc> {
    let part = |path: &str| told.said(path).unwrap().parse::<u32>().unwrap();
    chrono::NaiveDate::from_ymd_opt(
        part("Date/Year") as i32,
        part("Date/Month"),
        part("Date/Day"),
    )
    .unwrap()
    .and_hms_opt(part("Time/Hour"), part("Time/Minute"), part("Time/Second"))
    .unwrap()
    .and_utc()
}

/// A camera with everything there is to set.
async fn camera() -> (Arc<Camera>, Arc<Mutex<Shelf>>, Device) {
    let camera = Camera::new(Login::Digest);
    let shelf = Arc::new(Mutex::new(Shelf::new()));
    let held = shelf.clone();
    camera.script(move |asked| held.lock().unwrap().answer(asked));
    let device = Device::meet(camera.clone()).await;
    camera.forget();
    (camera, shelf, device)
}

fn fields(value: Value) -> Fields {
    value.as_object().unwrap().clone()
}

fn one() -> Target {
    Target::channel(1)
}

async fn steps(device: &Device, name: &str, to: &Target, wanted: Value) -> Vec<Step> {
    let mut sheet = device.sheet();
    sheet
        .change(name, to, &fields(wanted))
        .await
        .unwrap_or_else(|why| panic!("{name}: {why}"));
    sheet.steps().unwrap()
}

async fn refusal(device: &Device, name: &str, to: &Target, wanted: Value) -> String {
    let mut sheet = device.sheet();
    let why = sheet.change(name, to, &fields(wanted)).await.unwrap_err();
    assert!(
        sheet.steps().unwrap().is_empty(),
        "{why}: nothing is left of it"
    );
    assert!(why.is_surely_not_done());
    why.to_string()
}

/// Where two elements differ: paths, `@` before an attribute.
fn differences(was: &Element, is: &Element, at: &str, found: &mut Vec<String>) {
    let here = |name: &str| {
        if at.is_empty() {
            name.to_owned()
        } else {
            format!("{at}/{name}")
        }
    };
    let attributes = |element: &Element| -> BTreeMap<String, String> {
        element
            .attributes()
            .map(|(n, v)| (n.to_owned(), v.to_owned()))
            .collect()
    };
    let (a, b) = (attributes(was), attributes(is));
    for name in a
        .keys()
        .chain(b.keys().filter(|name| !a.contains_key(*name)))
    {
        if a.get(name) != b.get(name) {
            found.push(here(&format!("@{name}")));
        }
    }
    let (a, b): (Vec<_>, Vec<_>) = (was.elements().collect(), is.elements().collect());
    if a.is_empty() && b.is_empty() && was.text() != is.text() {
        found.push(at.to_owned());
    }
    let names = |all: &[&Element]| all.iter().map(|e| e.name().to_owned()).collect::<Vec<_>>();
    if names(&a) != names(&b) {
        found.push(format!("{at}: {:?} became {:?}", names(&a), names(&b)));
        return;
    }
    for (a, b) in a.into_iter().zip(b) {
        assert_eq!(a.space(), b.space(), "{}", a.name());
        differences(a, b, &here(a.name()), found);
    }
}

/// The standard has no "change this one value": what is left out of the object
/// is gone. Everything a device told goes back to it, a maker's own additions
/// in between included, and only what was asked for is different.
#[tokio::test]
async fn a_whole_object_goes_back_whole() {
    let cases: &[(&str, Value, Op, &str, &[&str])] = &[
        (
            "video.main",
            json!({"kbps": 2048}),
            Op::GetVideoEncoderConfigurations2,
            "Configuration",
            &["RateControl/BitrateLimit"],
        ),
        (
            "video.main",
            json!({"fps": 12, "key_every": 25, "rate": "cbr"}),
            Op::GetVideoEncoderConfigurations2,
            "Configuration",
            &[
                "@GovLength",
                "RateControl/@ConstantBitRate",
                "RateControl/FrameRateLimit",
            ],
        ),
        (
            "video.main",
            json!({"width": 1280, "height": 720, "quality": 100}),
            Op::GetVideoEncoderConfigurations2,
            "Configuration",
            &["Resolution/Width", "Resolution/Height", "Quality"],
        ),
        (
            "picture.look",
            json!({"brightness": 20}),
            Op::GetImagingSettings,
            "ImagingSettings",
            &["Brightness"],
        ),
        (
            "picture.backlight",
            json!({"mode": "wdr", "level": 60}),
            Op::GetImagingSettings,
            "ImagingSettings",
            &["WideDynamicRange/Mode", "WideDynamicRange/Level"],
        ),
        (
            "picture.daynight",
            json!({"mode": "bw"}),
            Op::GetImagingSettings,
            "ImagingSettings",
            &["IrCutFilter"],
        ),
        (
            "picture.exposure",
            json!({"longest_ms": 20}),
            Op::GetImagingSettings,
            "ImagingSettings",
            &["Exposure/MaxExposureTime"],
        ),
        (
            "picture.turn",
            json!({"turn": "none"}),
            Op::GetVideoSourceConfigurations2,
            "Configuration",
            &["Extension/Rotate: [\"Mode\", \"Degree\"] became [\"Mode\"]"],
        ),
        (
            "name.channel",
            json!({"text": "Gate 3"}),
            Op::GetOSDs2,
            "OSD",
            &["TextString/PlainText"],
        ),
        (
            "text.clock",
            json!({"left": 0.5}),
            Op::GetOSDs2,
            "OSD",
            &["Position/Pos/@x"],
        ),
        (
            "picture.masks",
            json!({"right": 0.9}),
            Op::GetMasks,
            "Mask",
            &["Polygon/Point/@x", "Polygon/Point/@x"],
        ),
    ];
    for (name, wanted, told_by, object, expected) in cases {
        let (camera, shelf, device) = camera().await;
        let was: Vec<Element> = shelf.lock().unwrap().lists[told_by].clone();
        let steps = steps(&device, name, &one(), wanted.clone()).await;
        assert_eq!(steps.len(), 1, "{name}");
        let op = steps[0].request.op();
        device.send(&steps[0].request).await.unwrap();
        let sent = camera.got(op).remove(0).body();
        let sent = sent.child(object).unwrap();
        let mark = sent.attribute("token");
        let was = was
            .iter()
            .find(|was| was.attribute("token") == mark)
            .unwrap();
        let mut found = Vec::new();
        differences(was, sent, "", &mut found);
        assert_eq!(&found, expected, "{name} {wanted}");
    }
    // A list goes back as a list: the ports that were not changed, and the
    // second port of one of them.
    let (camera, _, device) = camera().await;
    let steps = steps(&device, "network.ports", &one(), json!({"rtsp": 8554})).await;
    device.send(&steps[0].request).await.unwrap();
    let sent = camera.got(Op::SetNetworkProtocols).remove(0).body();
    let all: Vec<(String, Vec<&str>)> = sent
        .each("NetworkProtocols")
        .map(|p| {
            (
                p.said("Name").unwrap().to_owned(),
                p.each("Port").map(Element::text).collect(),
            )
        })
        .collect();
    assert_eq!(all[0], ("HTTP".to_owned(), vec!["80", "0"]));
    assert_eq!(all[1].0, "HTTPS");
    assert_eq!(all[2], ("RTSP".to_owned(), vec!["8554"]));
}

/// One change for every property there is a way for: sent, read back and found
/// to be so; and the same wanted again is nothing to send.
#[tokio::test]
async fn every_property_is_written_and_read_back() {
    let wanted = [
        ("name.device", json!({"text": "gate-3"})),
        ("name.channel", json!({"text": "Gate <3> & \"yard\" Ü"})),
        ("text.name", json!({"left": 0.25, "top": 0.75})),
        ("text.clock", json!({"enabled": false})),
        (
            "text.own",
            json!({"text": "No entry", "left": 0.5, "top": 0.5}),
        ),
        (
            "network.ipv4",
            json!({"dns1": "192.0.2.54", "dns2": "192.0.2.55"}),
        ),
        ("network.ports", json!({"http": 8080})),
        (
            "network.allow",
            json!({"enabled": true, "kind": "only", "only": ["192.0.2.0/24", "198.51.100.7"]}),
        ),
        ("network.search", json!({"enabled": false})),
        ("time.source", json!({"kind": "ntp", "server": "192.0.2.5"})),
        ("time.zone", json!({"offset_min": 330})),
        (
            "time.summer",
            json!({"enabled": true, "shift_min": 60, "from_month": 3, "from_week": "last",
            "from_day": "sun", "from_hour": 2, "to_month": 10, "to_week": "last", "to_day": "sun", "to_hour": 3}),
        ),
        ("time.now", json!({"now": "now"})),
        (
            "video.main",
            json!({"codec": "h265", "width": 1280, "height": 720, "fps": 12, "kbps": 1024,
            "rate": "cbr", "quality": 40, "key_every": 30}),
        ),
        ("video.light", json!({"kbps": 256})),
        (
            "picture.look",
            json!({"brightness": 10, "contrast": 90, "saturation": 0}),
        ),
        ("picture.sharp", json!({"sharpness": 75, "noise": 25})),
        ("picture.backlight", json!({"mode": "blc", "level": 30})),
        (
            "picture.exposure",
            json!({"mode": "auto", "shortest_ms": 1, "longest_ms": 33, "gain_max": 20}),
        ),
        ("picture.daynight", json!({"mode": "colour", "delay_s": 30})),
        ("picture.turn", json!({"turn": "flip"})),
        (
            "picture.masks",
            json!({"enabled": false, "left": 0.1, "top": 0.2, "right": 0.3, "bottom": 0.4}),
        ),
    ];
    let names: Vec<&str> = wanted.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        names,
        WAYS.iter().map(|way| way.property).collect::<Vec<_>>()
    );

    for (name, wanted) in wanted {
        let (camera, _, device) = camera().await;
        let mut sheet = device.sheet();
        sheet
            .change(name, &one(), &fields(wanted.clone()))
            .await
            .unwrap_or_else(|why| panic!("{name}: {why}"));
        // What is planned shows what it will be, before anything is sent.
        let planned = sheet.read(name, &one()).await.unwrap();
        let steps = sheet.steps().unwrap();
        assert!(!steps.is_empty(), "{name}");
        assert!(
            !sheet.off(&device).await.unwrap().is_empty(),
            "{name} is not so yet"
        );
        let writes = nocturne_onvif::Way::of(name).unwrap().writes;
        for step in &steps {
            let op = step.request.op();
            assert!(
                writes.contains(&op)
                    || writes
                        .iter()
                        .any(|w| nocturne_onvif::Way::newer(*w) == Some(op)),
                "{name} is written by {op:?}, which its row does not name"
            );
            device
                .send(&step.request)
                .await
                .unwrap_or_else(|why| panic!("{name}: {why}"));
        }
        assert_eq!(sheet.off(&device).await.unwrap(), [], "{name}");
        let mut after = device.sheet();
        let is = after.read(name, &one()).await.unwrap();
        for (field, value) in wanted.as_object().unwrap() {
            if name != "time.now" {
                assert_eq!(&is.values[field], value, "{name} {field}");
                assert_eq!(&planned.values[field], value, "{name} {field} as planned");
            }
        }
        // Its fields are those of its row and no others.
        let way = nocturne_onvif::Way::of(name).unwrap();
        for field in is.values.keys() {
            assert!(
                way.fields.iter().any(|(known, _)| known == field),
                "{name} {field}"
            );
        }
        if name != "time.now" {
            after.change(name, &one(), &fields(wanted)).await.unwrap();
            assert_eq!(after.steps().unwrap(), [], "{name}: it is so already");
        }
        camera.forget();
    }
}

#[tokio::test]
async fn a_field_the_device_did_not_tell_is_never_written() {
    let (_, shelf, device) = camera().await;
    *shelf.lock().unwrap().only(Op::GetImagingSettings) = recorded_all(
        "bosch_autodome_imaging",
        Op::GetImagingSettings,
        "ImagingSettings",
    )
    .remove(0);
    let mut sheet = device.sheet();
    let is = sheet.read("picture.sharp", &one()).await.unwrap();
    assert_eq!(is.values, fields(json!({})));
    let why = refusal(&device, "picture.sharp", &one(), json!({"sharpness": 50})).await;
    assert!(why.contains("does not tell it"), "{why}");
    let (_, _, device) = camera().await;
    // Words nobody knows, and numbers that are none.
    for (name, wanted, words) in [
        ("picture.look", json!({"gamma": 1}), "has no place for this"),
        ("record.keep", json!({"days": 1}), "has no place for this"),
        ("picture.look", json!({"brightness": 101}), "from 0 to 100"),
        ("picture.look", json!({"brightness": "50"}), "from 0 to 100"),
        (
            "picture.daynight",
            json!({"mode": "by_input"}),
            "is none of",
        ),
        (
            "video.main",
            json!({"width": 1919}),
            "1919x1080 is not offered: 1920x1080, 1280x720",
        ),
        ("video.main", json!({"fps": 24}), "24 is not offered"),
        (
            "video.main",
            json!({"codec": "h266"}),
            "is none of h264, h265",
        ),
        ("video.main", json!({"kbps": null}), "always has a limit"),
        (
            "network.ports",
            json!({"http": 554}),
            "is the port of RTSP already",
        ),
        (
            "name.device",
            json!({"text": "Gate 3"}),
            "letters, digits and hyphens",
        ),
        (
            "name.channel",
            json!({"text": " Gate"}),
            "begins or ends with a space",
        ),
        (
            "time.source",
            json!({"server": "10.0.0.300"}),
            "no address and no name",
        ),
        ("picture.turn", json!({"turn": "right"}), "is none of"),
        (
            "picture.masks",
            json!({"left": 0.9, "right": 0.1}),
            "must be more than left",
        ),
    ] {
        let why = refusal(&device, name, &one(), wanted).await;
        assert!(why.contains(words), "{name}: {why}");
    }
    let why = refusal(
        &device,
        "picture.look",
        &Target::channel(2),
        json!({"brightness": 1}),
    )
    .await;
    assert!(why.contains('2'), "{why}");
}

/// Our 0 to 100 on a scale that goes to 255 loses nothing that was not asked
/// to change: 50 wanted where 50 is, is nothing to send.
#[tokio::test]
async fn a_number_that_says_the_same_keeps_the_devices_digits() {
    let (_, _, device) = camera().await;
    let mut sheet = device.sheet();
    let look = sheet.read("picture.look", &one()).await.unwrap();
    assert_eq!(look.values["brightness"], 50);
    sheet
        .change(
            "picture.look",
            &one(),
            &fields(json!({"brightness": 50, "saturation": 7})),
        )
        .await
        .unwrap();
    let steps = sheet.steps().unwrap();
    let shown = steps[0].request.shown();
    assert!(shown.contains(">128.00</tt:Brightness>"), "{shown}");
    assert!(shown.contains(">7</tt:ColorSaturation>"), "{shown}");
}

/// Two hundred metres of cable and a ladder hang on this order.
#[tokio::test]
async fn gateway_and_address_go_out_in_the_order_that_keeps_the_way_open() {
    // The new gateway lies in the network the camera is in now: gateway first,
    // proven by reading before the address is sent.
    let (camera, _, device) = camera().await;
    let wanted = json!({"address": "192.0.2.15", "gateway": "192.0.2.2", "dns1": "192.0.2.54"});
    let plan = steps(&device, "network.ipv4", &one(), wanted).await;
    let ops: Vec<Op> = plan.iter().map(|step| step.request.op()).collect();
    assert_eq!(
        ops,
        [
            Op::SetDNS,
            Op::SetNetworkDefaultGateway,
            Op::SetNetworkInterfaces
        ]
    );
    assert!(plan.iter().all(|step| step.at.is_none()));
    let proof = plan[1].first.as_ref().unwrap();
    let off = device.off(proof).await.unwrap();
    assert_eq!(
        (off[0].field.as_str(), &off[0].found),
        ("gateway", &Some(json!("192.0.2.1")))
    );
    device.send(&plan[1].request).await.unwrap();
    assert_eq!(device.off(proof).await.unwrap(), []);
    device.send(&plan[2].request).await.unwrap();
    let sent = camera.got(Op::SetNetworkInterfaces).remove(0).body();
    let sent = sent.child("NetworkInterface").unwrap();
    // Nothing of the rest of the object, which could switch the link or IPv6.
    let parts: Vec<&str> = sent.elements().map(Element::name).collect();
    assert_eq!(parts, ["IPv4"]);
    assert_eq!(sent.said("IPv4/Manual/Address"), Some("192.0.2.15"));

    // Another network: the address first, and the gateway from there.
    let (camera, _, device) = self::camera().await;
    camera.from("192.0.2.200");
    let wanted = json!({"address": "198.51.100.15", "prefix": 24, "gateway": "198.51.100.1"});
    // From here nobody could send the second one any more.
    let why = refusal(&device, "network.ipv4", &one(), wanted.clone()).await;
    assert!(
        why.contains("only from a computer in the network of 198.51.100.15/24"),
        "{why}"
    );
    camera.from("198.51.100.7");
    let plan = steps(&device, "network.ipv4", &one(), wanted).await;
    let ops: Vec<Op> = plan.iter().map(|step| step.request.op()).collect();
    assert_eq!(
        ops,
        [Op::SetNetworkInterfaces, Op::SetNetworkDefaultGateway]
    );
    assert!(plan.iter().all(|step| step.first.is_none()));
    assert_eq!(plan[0].at, None);
    assert_eq!(plan[1].at.as_deref(), Some("198.51.100.15"));
}

#[tokio::test]
async fn an_address_that_cannot_work_is_refused_before_it_is_sent() {
    let (_, _, device) = camera().await;
    for (wanted, words) in [
        (
            json!({"address": "192.0.2.255"}),
            "the network itself or its broadcast",
        ),
        (
            json!({"address": "192.0.2.0"}),
            "the network itself or its broadcast",
        ),
        (
            json!({"address": "0.0.0.0"}),
            "no address a device could have",
        ),
        (
            json!({"address": "224.0.0.1"}),
            "no address a device could have",
        ),
        (
            json!({"address": "192.0.2.15", "prefix": 31}),
            "from 1 to 30",
        ),
        (
            json!({"gateway": "198.51.100.1"}),
            "does not lie in the network of 192.0.2.14/24",
        ),
        (
            json!({"address": "198.51.100.15"}),
            "does not lie in the network of 198.51.100.15/24",
        ),
        (
            json!({"gateway": "192.0.2.14"}),
            "is the address of the device itself",
        ),
        (
            json!({"dhcp": true, "address": "192.0.2.15"}),
            "comes from the DHCP server",
        ),
    ] {
        let why = refusal(&device, "network.ipv4", &one(), wanted.clone()).await;
        assert!(why.contains(words), "{wanted}: {why}");
    }
}

#[tokio::test]
async fn a_list_of_who_may_talk_to_it_never_shuts_this_computer_out() {
    let (camera, _, device) = camera().await;
    camera.from("192.0.2.200");
    for wanted in [
        json!({"enabled": true, "kind": "only", "only": ["198.51.100.0/24"]}),
        json!({"enabled": true, "kind": "never", "never": ["192.0.2.0/24"]}),
    ] {
        let why = refusal(&device, "network.allow", &one(), wanted).await;
        assert!(why.contains("would shut out this computer"), "{why}");
    }
    let wanted = json!({"enabled": true, "kind": "only", "only": ["192.0.2.0/24"]});
    let plan = steps(&device, "network.allow", &one(), wanted).await;
    device.send(&plan[0].request).await.unwrap();
    // Off is a list that holds nobody back.
    let plan = steps(&device, "network.allow", &one(), json!({"enabled": false})).await;
    device.send(&plan[0].request).await.unwrap();
    let sent = camera.got(Op::SetIPAddressFilter).remove(1).body();
    let filter = sent.child("IPAddressFilter").unwrap();
    assert_eq!(filter.said("Type"), Some("Deny"));
    assert!(filter.child("IPv4Address").is_none());
}

/// Zone and clock are one object. Whoever changes the zone did not ask for the
/// clock to be set, and a camera that is seven minutes ahead stays that.
#[tokio::test]
async fn a_new_zone_does_not_set_the_clock() {
    let (camera, shelf, device) = camera().await;
    let plan = steps(&device, "time.zone", &one(), json!({"offset_min": 120})).await;
    camera.wait(std::time::Duration::from_secs(600));
    device.send(&plan[0].request).await.unwrap();
    let off = shelf.lock().unwrap().clock_off;
    assert!(
        (off - TimeDelta::minutes(7)).abs() <= TimeDelta::seconds(1),
        "{off}"
    );
    assert_eq!(
        shelf
            .lock()
            .unwrap()
            .only(Op::GetSystemDateAndTime)
            .said("TimeZone/TZ"),
        Some("UTC-2")
    );
    // Set by this computer's clock, it is right at the moment of sending.
    let plan = steps(&device, "time.now", &one(), json!({"now": "now"})).await;
    camera.wait(std::time::Duration::from_secs(600));
    device.send(&plan[0].request).await.unwrap();
    let off = shelf.lock().unwrap().clock_off;
    assert!(off.abs() <= TimeDelta::seconds(1), "{off}");
    let clock = device
        .ask(
            Op::GetSystemDateAndTime,
            nocturne_onvif::Args::none(),
            Purpose::Read,
        )
        .await;
    let now = nocturne_onvif::Call::now(&*camera);
    assert!(Clock::read(&clock.unwrap(), now, now).unwrap().off_ms.abs() <= 1500);

    // One that follows a server is not set by hand.
    shelf
        .lock()
        .unwrap()
        .only(Op::GetSystemDateAndTime)
        .at_mut("DateTimeType")
        .unwrap()
        .set_text("NTP");
    let why = refusal(&device, "time.now", &one(), json!({"now": "now"})).await;
    assert!(why.contains("is set by its time server"), "{why}");
}

/// Lists: made, found again by the mark the device chose, and taken away.
#[tokio::test]
async fn lines_and_masks_are_made_and_taken_away() {
    let (camera, shelf, device) = camera().await;
    let mut sheet = device.sheet();
    for (slot, text) in [(0, "First"), (1, "Second")] {
        let wanted = json!({"text": text, "left": 0.5, "top": 0.1});
        sheet
            .change("text.own", &one().slot(slot), &fields(wanted))
            .await
            .unwrap();
        let wanted = json!({"enabled": true, "left": 0.0, "top": 0.0, "right": 0.1, "bottom": 0.1});
        sheet
            .change("picture.masks", &one().slot(slot + 1), &fields(wanted))
            .await
            .unwrap();
    }
    for step in sheet.steps().unwrap() {
        device.send(&step.request).await.unwrap();
    }
    assert_eq!(sheet.off(&device).await.unwrap(), []);
    // A new one looks like those that are there.
    let made = camera.got(Op::CreateOSD2).remove(0).body();
    assert_eq!(made.said("OSD/TextString/FontSize"), Some("32"));
    assert_eq!(
        camera
            .got(Op::CreateMask)
            .remove(0)
            .body()
            .said("Mask/Type"),
        Some("Pixelated")
    );

    let mut sheet = device.sheet();
    let second = sheet.read("text.own", &one().slot(1)).await.unwrap();
    assert_eq!(
        (&second.values["text"], second.slots),
        (&json!("Second"), Some(2))
    );
    let mark = second.mark.unwrap();
    // The first one goes; the second is meant by its mark all the same.
    sheet
        .change("text.own", &one(), &fields(json!({"enabled": false})))
        .await
        .unwrap();
    let to = one().mark(&mark);
    sheet
        .change("text.own", &to, &fields(json!({"text": "Third"})))
        .await
        .unwrap();
    for step in sheet.steps().unwrap() {
        device.send(&step.request).await.unwrap();
    }
    assert_eq!(sheet.off(&device).await.unwrap(), []);
    let texts: Vec<String> = shelf.lock().unwrap().lists[&Op::GetOSDs2]
        .iter()
        .filter_map(|osd| osd.said("TextString/PlainText").map(str::to_owned))
        .collect();
    assert_eq!(texts, ["Camera 01", "Third"]);

    // There is room for one clock, and it is there.
    let (_, shelf, device) = self::camera().await;
    let limits = device.sheet().limits("text.own", &one()).await.unwrap();
    assert_eq!(limits["slots"]["max"], 9);
    let mut full = shelf.lock().unwrap().lists[&Op::GetOSDs2].clone();
    for n in 0..12 {
        let mut more = full[1].clone();
        more.set_attribute("token", format!("t{n}"));
        full.push(more);
    }
    shelf.lock().unwrap().lists.insert(Op::GetOSDs2, full);
    let wanted = json!({"text": "x", "left": 0, "top": 0});
    let why = refusal(&device, "text.own", &one().slot(20), wanted).await;
    assert!(why.contains("has no room"), "{why}");
}

/// Older cameras have the older media service only, and are written by it.
#[tokio::test]
async fn what_the_older_service_told_is_written_by_the_older_service() {
    let camera = Camera::at(
        Login::Open,
        nocturne_onvif::Reached::new(false, "192.168.2.236", 8000),
    );
    camera.with(|state| state.answers.remove(&Op::GetServices));
    camera.says(
        Op::GetCapabilities,
        recorded("reolink_trackmix_capabilities"),
    );
    camera.says(Op::GetProfiles, recorded("reolink_trackmix_profiles"));
    camera.says(Op::GetVideoSources, message(
        "<trt:GetVideoSourcesResponse><trt:VideoSources token=\"000\"><tt:Framerate>25</tt:Framerate>\
         <tt:Resolution><tt:Width>3840</tt:Width><tt:Height>2160</tt:Height></tt:Resolution>\
         </trt:VideoSources></trt:GetVideoSourcesResponse>",
    ));
    // The settings as the recorded profiles hold them.
    let profiles = tree(Op::GetProfiles, &recorded("reolink_trackmix_profiles")).unwrap();
    let all: String = profiles
        .each("Profiles")
        .map(|p| {
            xml::write(&renamed(
                p.child("VideoEncoderConfiguration").unwrap(),
                "Configurations",
            ))
        })
        .collect();
    camera.says(Op::GetVideoEncoderConfigurations, message(&format!(
        "<trt:GetVideoEncoderConfigurationsResponse>{all}</trt:GetVideoEncoderConfigurationsResponse>"
    )));
    camera.says(
        Op::SetVideoEncoderConfiguration,
        message("<trt:SetVideoEncoderConfigurationResponse/>"),
    );
    let device = Device::meet(camera.clone()).await;
    let plan = steps(
        &device,
        "video.light",
        &one(),
        json!({"kbps": 512, "key_every": 40}),
    )
    .await;
    assert_eq!(plan[0].request.op(), Op::SetVideoEncoderConfiguration);
    device.send(&plan[0].request).await.unwrap();
    let sent = camera
        .got(Op::SetVideoEncoderConfiguration)
        .remove(0)
        .body();
    let was = profiles
        .each("Profiles")
        .nth(1)
        .unwrap()
        .child("VideoEncoderConfiguration")
        .unwrap();
    let mut found = Vec::new();
    differences(was, sent.child("Configuration").unwrap(), "", &mut found);
    assert_eq!(found, ["RateControl/BitrateLimit", "H264/GovLength"]);
    assert_eq!(
        sent.child("Configuration").unwrap().attribute("token"),
        Some("001")
    );
    assert_eq!(sent.said("ForcePersistence"), Some("true"));
}

/// A question that got no answer is not "there is nothing to set".
#[tokio::test]
async fn silence_is_no_reading_and_no_refusal() {
    let (camera, _, device) = camera().await;
    camera.script(|_| Some(Err(NoAnswer::Timeout)));
    for way in WAYS {
        let why = device.sheet().read(way.property, &one()).await.unwrap_err();
        assert_eq!(why.word(), Word::Timeout, "{}", way.property);
    }
    // One of three parts is missing: the rest is told, and that one is named.
    let (camera, shelf, device) = self::camera().await;
    shelf
        .lock()
        .unwrap()
        .lists
        .remove(&Op::GetNetworkDefaultGateway);
    let found = device.sheet().read("network.ipv4", &one()).await.unwrap();
    assert!(!found.values.contains_key("gateway"));
    assert_eq!(found.values["address"], "192.0.2.14");
    assert!(
        found
            .notes
            .iter()
            .any(|note| note.starts_with("Its gateway: ")),
        "{:?}",
        found.notes
    );
    let why = refusal(
        &device,
        "network.ipv4",
        &one(),
        json!({"gateway": "192.0.2.2"}),
    )
    .await;
    assert!(why.contains("does not have this"), "{why}");
    drop(camera);
}

/// What was approved is what is sent: the text a plan is bound to is the same
/// whenever it is written, and holds every value.
#[tokio::test]
async fn a_plan_is_the_same_text_until_something_in_it_changes() {
    let shown = |plan: Vec<Step>| plan.iter().map(|s| s.request.shown()).collect::<Vec<_>>();
    let wanted = json!({"offset_min": 120});
    let (camera, _, device) = camera().await;
    let first = shown(steps(&device, "time.zone", &one(), wanted.clone()).await);
    camera.wait(std::time::Duration::from_secs(3600));
    let second = shown(steps(&device, "time.zone", &one(), wanted).await);
    assert_eq!(first, second);
    let other = shown(steps(&device, "time.zone", &one(), json!({"offset_min": 60 * 3})).await);
    assert_ne!(first, other);
    // And the question itself is refused where it does not belong.
    let wrong = question(
        Op::SetOSD,
        &nocturne_onvif::Args::none(),
        Purpose::Use,
        None,
    );
    assert!(matches!(
        Failure::from(wrong.unwrap_err()),
        Failure::Unasked(_)
    ));
}
