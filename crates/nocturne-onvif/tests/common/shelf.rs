//! What a camera holds that has everything there is to set: it keeps what it is
//! told and gives it back as it got it.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, TimeDelta, Utc};
use nocturne_onvif::{Device, Op, tree, xml};
use xml::Element;

use super::*;

pub const TT: &str = "http://www.onvif.org/ver10/schema";

/// What the camera holds: for each question the elements it answers with.
pub struct Shelf {
    pub lists: BTreeMap<Op, Vec<Element>>,
    pub clock_off: TimeDelta,
    pub made: u32,
}

pub fn element(text: &str) -> Element {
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

pub fn recorded_all(name: &str, op: Op, entry: &str) -> Vec<Element> {
    let answer = tree(op, &recorded(name)).unwrap();
    answer.each(entry).cloned().collect()
}

/// The same element under another name, as a question and its answer have it.
pub fn renamed(element: &Element, name: &str) -> Element {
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
pub fn gathered(body: &Element, name: &str) -> Element {
    Element::new(TT, name).with_all(body.elements().map(|part| renamed(part, part.name())))
}

impl Shelf {
    /// Objects that were recorded, and beside them the smallest the schema
    /// allows where nobody has published one.
    pub fn new() -> Shelf {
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

    pub fn only(&mut self, op: Op) -> &mut Element {
        &mut self.lists.get_mut(&op).unwrap()[0]
    }

    pub fn answer(&mut self, asked: &Asked) -> Option<Said> {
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

pub fn moment(told: &Element) -> DateTime<Utc> {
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
pub async fn camera() -> (Arc<Camera>, Arc<Mutex<Shelf>>, Device) {
    let camera = Camera::new(Login::Digest);
    let shelf = Arc::new(Mutex::new(Shelf::new()));
    let held = shelf.clone();
    camera.script(move |asked| held.lock().unwrap().answer(asked));
    let device = Device::meet(camera.clone()).await;
    camera.forget();
    (camera, shelf, device)
}
