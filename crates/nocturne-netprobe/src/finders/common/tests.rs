use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use super::*;
use crate::finders::Card;
use crate::traces::tests::{Dice, field};

fn heard(from: &str, bytes: &[u8]) -> Heard {
    Heard {
        bytes: bytes.to_vec(),
        from: from.parse().unwrap(),
        card: Card {
            name: "eth0".into(),
            address: "192.168.12.5".parse().unwrap(),
            prefix: 24,
            tunnel: false,
        },
        at: 7,
    }
}

fn question(common: Common, number: &str) -> Question {
    Question {
        number: number.to_owned(),
        ..common.questions().remove(0)
    }
}

fn read(common: Common, from: &str, bytes: &[u8]) -> Result<Read, Unread> {
    let read = question(common, NUMBER).read(&heard(from, bytes));
    let packs = nocturne_identify::Packs::built_in();
    for seen in read.iter().flat_map(|read| &read.seen) {
        assert!(
            packs.fields().any(|field| field == seen.field),
            "{} is no field",
            seen.field
        );
    }
    read
}

const NUMBER: &str = "a86f9421-b764-4256-8762-5ed0d8602a9c";

// Answers of a Hikvision DFI6256TE and a TP-Link Tapo C200, as the documentation of EdgeX Foundry
// prints them (Apache-2.0, docs_src/microservices/device/services/device-onvif-camera/
// supplementary-info/ws-discovery.md). The namespaces it leaves out with `...` are filled in by the
// standard.
const HIKVISION: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<env:Envelope xmlns:env="http://www.w3.org/2003/05/soap-envelope"
 xmlns:wsadis="http://schemas.xmlsoap.org/ws/2004/08/addressing"
 xmlns:d="http://schemas.xmlsoap.org/ws/2005/04/discovery"
 xmlns:dn="http://www.onvif.org/ver10/network/wsdl" xmlns:tds="http://www.onvif.org/ver10/device/wsdl">
<env:Header>
<wsadis:MessageID>urn:uuid:cea94000-fb96-11b3-8260-686dbc5cb15d</wsadis:MessageID>
<wsadis:RelatesTo>uuid:a86f9421-b764-4256-8762-5ed0d8602a9c</wsadis:RelatesTo>
<wsadis:To>http://schemas.xmlsoap.org/ws/2004/08/addressing/role/anonymous</wsadis:To>
<wsadis:Action>http://schemas.xmlsoap.org/ws/2005/04/discovery/ProbeMatches</wsadis:Action>
<d:AppSequence InstanceId="1637072188" MessageNumber="17"/>
</env:Header>
<env:Body><d:ProbeMatches><d:ProbeMatch>
<wsadis:EndpointReference><wsadis:Address>urn:uuid:cea94000-fb96-11b3-8260-686dbc5cb15d</wsadis:Address></wsadis:EndpointReference>
<d:Types>dn:NetworkVideoTransmitter tds:Device</d:Types>
<d:Scopes>onvif://www.onvif.org/type/video_encoder onvif://www.onvif.org/Profile/Streaming onvif://www.onvif.org/MAC/68:6d:bc:5c:b1:5d onvif://www.onvif.org/hardware/DFI6256TE http:123</d:Scopes>
<d:XAddrs>http://192.168.12.123/onvif/device_service</d:XAddrs>
<d:MetadataVersion>10</d:MetadataVersion>
</d:ProbeMatch></d:ProbeMatches></env:Body></env:Envelope>"#;

const TAPO: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<SOAP-ENV:Envelope xmlns:SOAP-ENV="http://www.w3.org/2003/05/soap-envelope"
 xmlns:wsa="http://schemas.xmlsoap.org/ws/2004/08/addressing"
 xmlns:wsdd="http://schemas.xmlsoap.org/ws/2005/04/discovery" xmlns:tdn="http://www.onvif.org/ver10/network/wsdl">
<SOAP-ENV:Header>
<wsa:MessageID>uuid:a86f9421-b764-4256-8762-5ed0d8602a9c</wsa:MessageID>
<wsa:RelatesTo>uuid:a86f9421-b764-4256-8762-5ed0d8602a9c</wsa:RelatesTo>
</SOAP-ENV:Header>
<SOAP-ENV:Body><wsdd:ProbeMatches><wsdd:ProbeMatch>
<wsa:EndpointReference><wsa:Address>uuid:3fa1fe68-b915-4053-a3e1-c006c3afec0e</wsa:Address>
<wsa:ReferenceProperties></wsa:ReferenceProperties><wsa:PortType>ttl</wsa:PortType></wsa:EndpointReference>
<wsdd:Types>tdn:NetworkVideoTransmitter</wsdd:Types>
<wsdd:Scopes>onvif://www.onvif.org/name/TP-IPC onvif://www.onvif.org/hardware/MODEL onvif://www.onvif.org/Profile/Streaming onvif://www.onvif.org/location/ShenZhen onvif://www.onvif.org/type/NetworkVideoTransmitter </wsdd:Scopes>
<wsdd:XAddrs>http://192.168.12.128:2020/onvif/device_service</wsdd:XAddrs>
<wsdd:MetadataVersion>1</wsdd:MetadataVersion>
</wsdd:ProbeMatch></wsdd:ProbeMatches></SOAP-ENV:Body></SOAP-ENV:Envelope>"#;

/// A printer's answer by the Devices Profile for Web Services, with its description here.
fn printer(at: &str) -> String {
    format!(
        r#"<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope" xmlns:a="http://schemas.xmlsoap.org/ws/2004/08/addressing" xmlns:d="http://schemas.xmlsoap.org/ws/2005/04/discovery" xmlns:p="http://schemas.xmlsoap.org/ws/2006/02/devprof" xmlns:w="http://schemas.microsoft.com/windows/2006/08/wdp/print">
<s:Header><a:RelatesTo>urn:uuid:{NUMBER}</a:RelatesTo></s:Header><s:Body><d:ProbeMatches><d:ProbeMatch>
<a:EndpointReference><a:Address>urn:uuid:16a65700-007c-1000-bb49-3c2af4000001</a:Address></a:EndpointReference>
<d:Types>p:Device w:PrintDeviceType</d:Types><d:XAddrs>{at}</d:XAddrs>
</d:ProbeMatch></d:ProbeMatches></s:Body></s:Envelope>"#
    )
}

#[test]
fn a_camera_of_the_open_standard_tells_its_board_its_mac_and_its_number() {
    let read = read(Common::Onvif, "192.168.12.123:3702", HIKVISION.as_bytes()).unwrap();
    let seen = &read.seen;
    assert_eq!(field(seen, "onvif.answers"), &json!(true));
    assert_eq!(
        field(seen, "onvif.types"),
        &json!(["NetworkVideoTransmitter", "Device"])
    );
    assert_eq!(field(seen, "onvif.scope.hardware"), "DFI6256TE");
    assert_eq!(field(seen, "onvif.scope.mac"), "68:6d:bc:5c:b1:5d");
    assert_eq!(
        field(seen, "onvif.endpoint"),
        "urn:uuid:cea94000-fb96-11b3-8260-686dbc5cb15d"
    );
    assert_eq!(seen[0].via, "192.168.12.123:3702");
    assert_eq!(seen[0].at, 7);
    assert!(read.then.is_empty());

    let other = super::tests::read(Common::Onvif, "192.168.12.128:3702", TAPO.as_bytes()).unwrap();
    assert_eq!(field(&other.seen, "onvif.scope.name"), "TP-IPC");
    assert_eq!(field(&other.seen, "onvif.scope.location"), "ShenZhen");
}

#[test]
fn three_questions_go_out_because_one_with_three_kinds_is_answered_by_nobody() {
    let questions = Common::Onvif.questions();
    let texts: Vec<String> = questions
        .iter()
        .map(|question| String::from_utf8(question.packet.bytes.clone()).unwrap())
        .collect();
    assert_eq!(texts.len(), 3);
    assert!(texts[0].contains("<d:Types>tds:Device</d:Types>"));
    assert!(texts[1].contains("<d:Types>dn:NetworkVideoTransmitter</d:Types>"));
    assert!(!texts[2].contains("Types"));
    let numbers: std::collections::HashSet<&str> = questions
        .iter()
        .map(|question| question.number.as_str())
        .collect();
    assert_eq!(numbers.len(), 3, "each with a number of its own");
    for (question, text) in questions.iter().zip(&texts) {
        assert!(text.contains(&format!("urn:uuid:{}<", question.number)));
        assert_eq!(question.packet.port, 3702);
        assert_eq!(question.packet.again_ms.len(), 2, "sent three times");
        nocturne_onvif::xml::read(text.as_bytes()).unwrap();
    }
}

#[test]
fn an_answer_to_somebody_elses_question_is_not_taken() {
    let other = HIKVISION.replace(NUMBER, "00000000-0000-4000-8000-000000000000");
    assert_eq!(
        read(Common::Onvif, "192.168.12.123:3702", other.as_bytes()),
        Err(Unread::ToSomebodyElse)
    );
    // Some leave out which question they answer: taken, and said.
    let none = HIKVISION.replace("RelatesTo", "Nothing");
    let read = read(Common::Onvif, "192.168.12.123:3702", none.as_bytes()).unwrap();
    assert!(read.seen.iter().all(|seen| seen.note.is_some()));
}

#[test]
fn a_description_is_fetched_only_from_whoever_answered() {
    let trace = |from: &str, at: &str| {
        read(Common::Onvif, from, printer(at).as_bytes())
            .unwrap()
            .then
    };
    let own = "http://192.168.12.40:5357/16a65700";
    assert_eq!(
        trace("192.168.12.40:3702", own),
        [Trace::WsDescription {
            port: 5357,
            path: "/16a65700".into(),
            endpoint: "urn:uuid:16a65700-007c-1000-bb49-3c2af4000001".into(),
        }]
    );
    assert_eq!(
        trace(
            "192.168.12.40:3702",
            &format!("http://[fe80::1]:5357/x {own}")
        )
        .len(),
        1,
        "the one of several that is its own"
    );
    for elsewhere in [
        "http://192.168.12.1:80/reboot",
        "http://printer.example:5357/a",
        "http://192.168.12.40.example/a",
        "http://192.168.12.40@192.168.12.1/a",
        "ftp://192.168.12.40/a",
        "/a",
        "",
    ] {
        assert!(
            trace("192.168.12.40:3702", elsewhere).is_empty(),
            "{elsewhere}"
        );
        let answer = format!("HTTP/1.1 200 OK\r\nSERVER: x\r\nLOCATION: {elsewhere}\r\n\r\n");
        let ssdp = read(Common::Ssdp, "192.168.12.40:1900", answer.as_bytes()).unwrap();
        assert!(ssdp.then.is_empty(), "{elsewhere}");
    }
}

#[test]
fn a_box_that_answers_for_others_is_heard_about_itself_only() {
    // A recorder's or a proxy's answer with two in it, the second at its own address.
    let two = TAPO.replace(
        "<wsdd:ProbeMatches>",
        "<wsdd:ProbeMatches><wsdd:ProbeMatch><wsa:EndpointReference><wsa:Address>urn:uuid:1\
         </wsa:Address></wsa:EndpointReference><wsdd:Types>tdn:NetworkVideoTransmitter</wsdd:Types>\
         <wsdd:Scopes>onvif://www.onvif.org/name/Other</wsdd:Scopes>\
         <wsdd:XAddrs>http://192.168.12.99/onvif/device_service</wsdd:XAddrs></wsdd:ProbeMatch>",
    );
    let own = read(Common::Onvif, "192.168.12.128:3702", two.as_bytes()).unwrap();
    assert_eq!(field(&own.seen, "onvif.scope.name"), "TP-IPC");
    assert_eq!(
        read(Common::Onvif, "192.168.12.7:3702", two.as_bytes()),
        Err(Unread::ToSomebodyElse)
    );
}

#[test]
fn what_a_camera_says_when_it_is_plugged_in_is_marked_as_said_by_itself() {
    let hello = TAPO
        .replace("<wsdd:ProbeMatches><wsdd:ProbeMatch>", "<wsdd:Hello>")
        .replace("</wsdd:ProbeMatch></wsdd:ProbeMatches>", "</wsdd:Hello>")
        .replace(
            &format!("uuid:{NUMBER}</wsa:RelatesTo>"),
            "uuid:1</wsa:RelatesTo>",
        );
    let read = read(Common::Onvif, "192.168.12.128:3702", hello.as_bytes()).unwrap();
    assert!(!read.seen.is_empty());
    let plain = super::tests::read(Common::Onvif, "192.168.12.128:3702", TAPO.as_bytes()).unwrap();
    assert_ne!(read.seen, plain.seen);
    assert_eq!(read.seen[0], plain.seen[0].clone().announced());
}

#[test]
fn the_names_a_person_gave_come_out_of_their_percent_signs() {
    assert_eq!(wsd::decoded("Gate%20North%20%C3%96st"), "Gate North Öst");
    assert_eq!(wsd::decoded("100%"), "100%");
    assert_eq!(wsd::decoded("%zz%2"), "%zz%2");
    assert_eq!(
        wsd::decoded("%ff"),
        "\u{fffd}",
        "shown with a mark, not dropped"
    );
}

#[test]
fn a_printer_describes_itself_and_what_came_from_it_goes_back_as_text() {
    let question = wsd::describe("urn:uuid:1</a:To><evil/>\"&");
    let sent = nocturne_onvif::xml::read(question.as_bytes()).unwrap();
    assert_eq!(sent.said("Header/To"), Some("urn:uuid:1</a:To><evil/>\"&"));
    assert!(sent.find("evil").is_none());

    // By the schema of the profile (`ThisModel`, `ThisDevice`).
    let answer = r#"<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope" xmlns:p="http://schemas.xmlsoap.org/ws/2006/02/devprof" xmlns:x="http://schemas.xmlsoap.org/ws/2004/09/mex">
<s:Body><x:Metadata><x:MetadataSection><p:ThisModel><p:Manufacturer>Brother</p:Manufacturer><p:ModelName>HL-L2350DW</p:ModelName></p:ThisModel></x:MetadataSection>
<x:MetadataSection><p:ThisDevice><p:FriendlyName>Floor 2</p:FriendlyName><p:FirmwareVersion>1.64</p:FirmwareVersion><p:SerialNumber>E1</p:SerialNumber></p:ThisDevice></x:MetadataSection></x:Metadata></s:Body></s:Envelope>"#;
    let seen = wsd::read_description(answer.as_bytes(), 0, "").unwrap();
    assert_eq!(field(&seen, "wsd.manufacturer"), "Brother");
    assert_eq!(field(&seen, "wsd.model"), "HL-L2350DW");
    assert_eq!(field(&seen, "wsd.serial"), "E1");
}

#[test]
fn a_upnp_device_tells_its_kind_and_describes_itself() {
    // By the form of the UPnP Device Architecture 1.1, 1.2.2 and 2.3.
    let notify = b"NOTIFY * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\n\
        LOCATION: http://192.168.12.40:49152/description.xml\r\n\
        NT: urn:schemas-upnp-org:device:MediaRenderer:1\r\nNTS: ssdp:alive\r\n\
        SERVER: Linux/3.10 UPnP/1.0 IpCamera/1.0\r\n\r\n";
    let seen = read(Common::Ssdp, "192.168.12.40:1900", notify).unwrap();
    assert_eq!(
        field(&seen.seen, "ssdp.device_type"),
        "urn:schemas-upnp-org:device:MediaRenderer:1"
    );
    assert_eq!(
        seen.then,
        [Trace::Description {
            port: 49152,
            path: "/description.xml".into()
        }]
    );
    let goodbye = String::from_utf8_lossy(notify).replace("alive", "byebye");
    assert_eq!(
        read(Common::Ssdp, "192.168.12.40:1900", goodbye.as_bytes()),
        Err(Unread::NotAnAnswer)
    );
    let our_own = &Common::Ssdp.questions()[0].packet.bytes;
    assert_eq!(
        read(Common::Ssdp, "192.168.12.5:1900", our_own),
        Err(Unread::NotAnAnswer)
    );

    let text = r#"<root xmlns="urn:schemas-upnp-org:device-1-0"><device>
<deviceType>urn:schemas-upnp-org:device:Basic:1</deviceType><friendlyName>Gate</friendlyName>
<manufacturer>AXIS</manufacturer><modelName>AXIS P3245-LVE</modelName><modelNumber>P3245-LVE</modelNumber>
<serialNumber>ACCC8E000001</serialNumber><deviceList><device><modelName>inner 1</modelName></device></deviceList>
</device></root>"#;
    let seen = ssdp::read_description(text.as_bytes(), 0, "").unwrap();
    assert_eq!(field(&seen, "ssdp.model"), "AXIS P3245-LVE");
    assert_eq!(field(&seen, "ssdp.manufacturer"), "AXIS");
    assert_eq!(field(&seen, "ssdp.serial"), "ACCC8E000001");
    let plain = text.replace("AXIS P3245-LVE", "Network Camera");
    let seen = ssdp::read_description(plain.as_bytes(), 0, "").unwrap();
    assert_eq!(
        field(&seen, "ssdp.model"),
        "P3245-LVE",
        "a sort of thing is no model"
    );
}

// ---------------------------------------------------------------- mDNS

/// The names of a message written out, one record after the other, as RFC 1035 has them.
struct Message(Vec<u8>, u16);

impl Message {
    fn new() -> Message {
        Message(Vec::new(), 0)
    }

    fn name(text: &str) -> Vec<u8> {
        let mut out = Vec::new();
        // A tab stands for a dot inside a name.
        for label in text.split('.') {
            out.push(label.len() as u8);
            out.extend(label.replace('\t', ".").bytes());
        }
        out.push(0);
        out
    }

    fn with(mut self, name: &str, kind: u16, data: &[u8]) -> Message {
        self.0.extend(Message::name(name));
        self.0.extend(kind.to_be_bytes());
        self.0.extend([0, 1, 0, 0, 0, 120]);
        self.0.extend((data.len() as u16).to_be_bytes());
        self.0.extend(data);
        self.1 += 1;
        self
    }

    fn pointer(self, name: &str, to: &str) -> Message {
        self.with(name, 12, &Message::name(to))
    }

    fn text(self, name: &str, entries: &[&str]) -> Message {
        let mut data = Vec::new();
        for entry in entries {
            data.push(entry.len() as u8);
            data.extend(entry.bytes());
        }
        self.with(name, 16, &data)
    }

    fn at(self, name: &str, host: &str) -> Message {
        let data = [&[0, 0, 0, 0, 2, 0x77][..], &Message::name(host)].concat();
        self.with(name, 33, &data)
    }

    fn bytes(self) -> Vec<u8> {
        let mut out = vec![0, 0, 0x84, 0, 0, 0];
        out.extend(self.1.to_be_bytes());
        out.extend([0; 4]);
        out.extend(self.0);
        out
    }
}

#[test]
fn a_printer_and_a_computer_announce_what_they_are() {
    // The keys are those of Apple's Bonjour Printing Specification 1.2.1.
    let printer = Message::new()
        .pointer(
            "_ipp._tcp.local",
            "Brother HL-L2350DW [3c2af4]._ipp._tcp.local",
        )
        .at(
            "Brother HL-L2350DW [3c2af4]._ipp._tcp.local",
            "BRW3C2AF4000001.local",
        )
        .text(
            "Brother HL-L2350DW [3c2af4]._ipp._tcp.local",
            &[
                "txtvers=1",
                "ty=Brother HL-L2350DW series",
                "note=Floor 2",
                "usb_MFG=Brother",
                "UUID=x",
            ],
        )
        .with("BRW3C2AF4000001.local", 1, &[192, 168, 12, 40])
        .bytes();
    let printer = read(Common::Mdns, "192.168.12.40:5353", &printer)
        .unwrap()
        .seen;
    assert_eq!(field(&printer, "mdns.type"), "_ipp._tcp");
    assert_eq!(field(&printer, "mdns.name"), "Brother HL-L2350DW [3c2af4]");
    assert_eq!(field(&printer, "mdns.host"), "BRW3C2AF4000001");
    assert_eq!(field(&printer, "mdns.txt.ty"), "Brother HL-L2350DW series");
    assert_eq!(field(&printer, "mdns.txt.usb_mfg"), "Brother");

    let computer = Message::new()
        .pointer("_smb._tcp.local", "Office\tMac._smb._tcp.local")
        .text(
            "Office\tMac._device-info._tcp.local",
            &["model=MacBookPro18,3"],
        )
        .bytes();
    let computer = read(Common::Mdns, "192.168.12.41:5353", &computer)
        .unwrap()
        .seen;
    assert_eq!(field(&computer, "mdns.name"), "Office.Mac");
    assert_eq!(field(&computer, "mdns.device_info"), "model=MacBookPro18,3");
}

#[test]
fn what_a_router_passes_on_from_another_segment_is_not_said_about_the_router() {
    let message = Message::new()
        .pointer("_ipp._tcp.local", "Far._ipp._tcp.local")
        .at("Far._ipp._tcp.local", "far.local")
        .with("far.local", 1, &[10, 9, 9, 9])
        .bytes();
    assert_eq!(
        read(Common::Mdns, "192.168.12.1:5353", &message),
        Err(Unread::ToSomebodyElse)
    );
    assert!(read(Common::Mdns, "10.9.9.9:5353", &message).is_ok());
}

#[test]
fn a_second_question_asks_for_what_the_first_answers_left_out() {
    let first = question(Common::Mdns, "");
    let answers = [
        heard(
            "192.168.12.40:5353",
            &Message::new()
                .pointer("_services._dns-sd._udp.local", "_ipp._tcp.local")
                .pointer("_services._dns-sd._udp.local", "_odd-thing._udp.local")
                .pointer("_http._tcp.local", "Gate._http._tcp.local")
                .pointer("_http._tcp.local", "Told._http._tcp.local")
                .text("Told._http._tcp.local", &["path=/"])
                .bytes(),
        ),
        heard("192.168.12.41:5353", b"no dns at all"),
    ];
    let second = first.next(&answers).unwrap();
    let text = String::from_utf8_lossy(&second.packet.bytes).into_owned();
    assert!(text.contains("_odd-thing"), "a kind nobody had asked for");
    assert!(!text.contains("_ipp"), "asked for already");
    assert!(text.contains("Gate"), "named and not described");
    assert!(!text.contains("Told"));
    assert!(second.next(&answers).is_none(), "and that is all");
    assert!(first.next(&[]).is_none());
    assert!(first.packet.bytes.len() <= nocturne_identify::finder::QUESTION_MAX);
}

// ------------------------------------------------------ one address at a time

#[test]
fn a_windows_computer_tells_its_name_and_its_card() {
    // By the form of RFC 1002, 4.2.18: two names and the address of the card.
    let mut answer = vec![0x12, 0x34, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 0, 32];
    answer.extend(b"CKAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
    answer.extend([0, 0, 0x21, 0, 1, 0, 0, 0, 0, 0, 83, 2]);
    for (name, kind, flags) in [(b"WORKGROUP      ", 0, 0x84), (b"RECEPTION-PC   ", 0, 0x04)] {
        answer.extend(name);
        answer.extend([kind, flags, 0]);
    }
    answer.extend([0x3c, 0x52, 0x82, 0, 0, 1]);
    answer.extend([0; 40]);
    let seen = read(Common::NetBios, "192.168.12.60:137", &answer)
        .unwrap()
        .seen;
    assert_eq!(field(&seen, "netbios.name"), "RECEPTION-PC");
    assert_eq!(field(&seen, "netbios.mac"), "3c:52:82:00:00:01");
    // Samba has no card to name.
    let length = answer.len();
    answer[length - 46..length - 40].fill(0);
    let seen = read(Common::NetBios, "192.168.12.60:137", &answer)
        .unwrap()
        .seen;
    assert_eq!(field(&seen, "netbios.mac"), &Value::Null);
    assert_eq!(
        read(Common::NetBios, "192.168.12.60:137", &netbios::bytes()),
        Err(Unread::NotAnAnswer),
        "a question is no answer"
    );
}

#[test]
fn an_engine_number_gives_the_maker_and_the_mac_that_stand_in_it() {
    // By RFC 3414, 3.2 and RFC 3411, 5: a report with an engine of Cisco, built from its MAC.
    let engine = [0x80, 0, 0, 9, 3, 0x04, 0x18, 0xd6, 0, 0, 1];
    let mut security = vec![4, engine.len() as u8];
    security.extend(engine);
    security.extend([2, 1, 5, 2, 2, 1, 0, 4, 0, 4, 0, 4, 0]);
    let mut outer = vec![0x30, security.len() as u8];
    outer.extend(&security);
    let mut message = vec![2, 1, 3, 0x30, 3, 2, 1, 1, 4, outer.len() as u8];
    message.extend(&outer);
    message.extend([0x30, 0]);
    // The long form of a length, as net-snmp writes it.
    let mut answer = vec![0x30, 0x82, 0, message.len() as u8];
    answer.extend(&message);
    let seen = read(Common::SnmpEngine, "192.168.12.1:161", &answer)
        .unwrap()
        .seen;
    assert_eq!(field(&seen, "snmp.engine_id"), "80000009030418d6000001");
    assert_eq!(field(&seen, "snmp.engine_number"), &json!(9));
    assert_eq!(field(&seen, "snmp.engine_mac"), "04:18:d6:00:00:01");
}

#[test]
fn no_datagram_however_broken_stops_a_reader() {
    let mut dice = Dice(0x5eed);
    let hello = TAPO.replace("ProbeMatches", "Hello");
    let printer = printer("http://192.168.12.40:5357/a");
    let mdns = Message::new()
        .pointer("_ipp._tcp.local", "Far._ipp._tcp.local")
        .at("Far._ipp._tcp.local", "far.local")
        .text("Far._ipp._tcp.local", &["ty=x", "mac=3c:52:82:00:00:01"])
        .with("far.local", 1, &[192, 168, 12, 40])
        .bytes();
    let samples: [(Common, &[u8]); 9] = [
        (Common::Onvif, HIKVISION.as_bytes()),
        (Common::Onvif, TAPO.as_bytes()),
        (Common::Onvif, hello.as_bytes()),
        (Common::Onvif, printer.as_bytes()),
        (
            Common::Ssdp,
            b"HTTP/1.1 200 OK\r\nSERVER: a\r\nLOCATION: http://192.168.12.40:1/a\r\n\r\n",
        ),
        (Common::Mdns, &mdns),
        (
            Common::NetBios,
            &[
                0x12, 0x34, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0x21, 0, 1, 0, 0, 0, 0, 0, 7, 1,
            ],
        ),
        (
            Common::SnmpEngine,
            &[
                0x30, 20, 2, 1, 3, 0x30, 0, 4, 9, 0x30, 7, 4, 5, 0x80, 0, 0, 9, 3,
            ],
        ),
        (Common::SnmpEngine, &[0x30, 0x84, 0xff, 0xff, 0xff, 0xff]),
    ];
    let questions: Vec<Question> = samples
        .iter()
        .map(|(common, _)| question(*common, NUMBER))
        .collect();
    let began = std::time::Instant::now();
    let mut rounds = 0;
    while began.elapsed() < std::time::Duration::from_secs(3) {
        for (question, (_, sample)) in questions.iter().zip(samples) {
            let heard = heard("192.168.12.40:3702", &dice.spoil(sample));
            let _ = question.read(&heard);
            let _ = question.next(std::slice::from_ref(&heard));
            let _ = ssdp::read_description(&heard.bytes, 0, "");
            let _ = wsd::read_description(&heard.bytes, 0, "");
            rounds += 1;
        }
    }
    assert!(rounds > 1_000, "{rounds}");
}

#[test]
fn every_common_search_has_a_name_that_leads_back_to_it_and_says_what_it_asks() {
    let packs = nocturne_identify::Packs::built_in();
    for common in Common::ALL {
        assert_eq!(Common::from_id(common.id()), Some(common));
        assert!(packs.fields().any(|field| field == common.one_is()));
        let questions = common.questions();
        assert!(
            common
                .says()
                .contains(&questions[0].packet.port.to_string())
        );
        for question in questions {
            assert!(question.packet.bytes.len() <= nocturne_identify::finder::QUESTION_MAX);
        }
    }
}

#[test]
fn an_endless_name_is_kept_no_longer_than_anybody_looks_at_it() {
    let max = nocturne_identify::FIELD_MAX;
    let answer = format!(
        "HTTP/1.1 200 OK\r\nST: urn:x:device:a:1\r\nSERVER: {}\r\n\r\n",
        "ü".repeat(max)
    );
    let seen = read(Common::Ssdp, "192.168.12.40:1900", answer.as_bytes()).unwrap();
    let server = field(&seen.seen, "ssdp.server").as_str().unwrap();
    assert_eq!(server, "ü".repeat(max / 2));
}

#[test]
fn an_answer_that_unfolds_into_gigabytes_is_refused_at_once() {
    let mut bomb = String::from("<?xml version=\"1.0\"?><!DOCTYPE a [<!ENTITY a0 \"ha\">");
    for nth in 1..40 {
        let before = nth - 1;
        bomb += &format!("<!ENTITY a{nth} \"&a{before};&a{before};\">");
    }
    let bomb = HIKVISION
        .replace(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
            &format!("{bomb}]>"),
        )
        .replace("DFI6256TE", "&a39;");
    let began = std::time::Instant::now();
    for common in [Common::Onvif, Common::Ssdp] {
        let _ = read(common, "192.168.12.123:3702", bomb.as_bytes()).is_ok_and(|read| {
            panic!("{read:?}");
        });
    }
    assert!(wsd::read_description(bomb.as_bytes(), 0, "").is_err());
    assert!(ssdp::read_description(bomb.as_bytes(), 0, "").is_err());
    assert!(began.elapsed() < std::time::Duration::from_secs(1));
}

#[test]
fn a_thousand_names_in_one_answer_are_cut_and_do_no_harm() {
    let mut message = Message::new();
    for nth in 0..1_000 {
        message = message.pointer(
            "_services._dns-sd._udp.local",
            &format!("_s{nth}._tcp.local"),
        );
    }
    let bytes = message.bytes();
    let began = std::time::Instant::now();
    if let Ok(read) = read(Common::Mdns, "192.168.12.40:5353", &bytes) {
        for seen in &read.seen {
            let length = seen.value.as_array().map_or(0, Vec::len);
            assert!(length <= nocturne_identify::LIST_MAX, "{seen:?}");
        }
    }
    let asked = question(Common::Mdns, NUMBER);
    let again = asked.next(&[heard("192.168.12.40:5353", &bytes)]);
    for question in again {
        assert!(question.packet.bytes.len() <= nocturne_identify::finder::QUESTION_MAX);
    }
    assert!(began.elapsed() < std::time::Duration::from_secs(2));
}
