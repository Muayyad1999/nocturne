//! The namespaces of the standard and of what it is built on.
//!
//! Reading goes by the name of an element and not by its namespace: devices
//! answer with last year's version of one, with another service's, with a bare
//! word. Writing goes by this list, to the letter.

/// SOAP 1.2, which the standard asks for.
pub const SOAP: &str = "http://www.w3.org/2003/05/soap-envelope";
/// Security header of the username token.
pub const WSSE: &str =
    "http://docs.oasis-open.org/wss/2004/01/oasis-200401-wss-wssecurity-secext-1.0.xsd";
pub const WSU: &str =
    "http://docs.oasis-open.org/wss/2004/01/oasis-200401-wss-wssecurity-utility-1.0.xsd";
/// Addressing as the event service uses it.
pub const WSA: &str = "http://www.w3.org/2005/08/addressing";
/// Addressing as the search on the network uses it, which is the older one.
pub const WSA_2004: &str = "http://schemas.xmlsoap.org/ws/2004/08/addressing";
pub const DISCOVERY: &str = "http://schemas.xmlsoap.org/ws/2005/04/discovery";
pub const WSNT: &str = "http://docs.oasis-open.org/wsn/b-2";
pub const WSTOP: &str = "http://docs.oasis-open.org/wsn/t-1";

/// The types all services share.
pub const TT: &str = "http://www.onvif.org/ver10/schema";
/// The kinds of device a search names.
pub const DN: &str = "http://www.onvif.org/ver10/network/wsdl";
/// The standard's own event topics.
pub const TOPICS: &str = "http://www.onvif.org/ver10/topics";

pub const DEVICE: &str = "http://www.onvif.org/ver10/device/wsdl";
pub const MEDIA: &str = "http://www.onvif.org/ver10/media/wsdl";
pub const MEDIA2: &str = "http://www.onvif.org/ver20/media/wsdl";
pub const IMAGING: &str = "http://www.onvif.org/ver20/imaging/wsdl";
pub const PTZ: &str = "http://www.onvif.org/ver20/ptz/wsdl";
pub const EVENTS: &str = "http://www.onvif.org/ver10/events/wsdl";
pub const SEARCH: &str = "http://www.onvif.org/ver10/search/wsdl";
pub const REPLAY: &str = "http://www.onvif.org/ver10/replay/wsdl";
pub const RECORDING: &str = "http://www.onvif.org/ver10/recording/wsdl";
pub const DEVICE_IO: &str = "http://www.onvif.org/ver10/deviceIO/wsdl";
pub const ANALYTICS: &str = "http://www.onvif.org/ver20/analytics/wsdl";

/// The prefixes everybody uses for them: ours when we write, and a device's
/// when it forgot to declare one.
const PREFIXES: [(&str, &str); 25] = [
    ("s", SOAP),
    ("wsse", WSSE),
    ("wsu", WSU),
    ("wsa", WSA),
    ("a", WSA_2004),
    ("d", DISCOVERY),
    ("wsnt", WSNT),
    ("wstop", WSTOP),
    ("tt", TT),
    ("dn", DN),
    ("tns1", TOPICS),
    ("tds", DEVICE),
    ("trt", MEDIA),
    ("tr2", MEDIA2),
    ("timg", IMAGING),
    ("tptz", PTZ),
    ("tev", EVENTS),
    ("tse", SEARCH),
    ("trp", REPLAY),
    ("trc", RECORDING),
    ("tmd", DEVICE_IO),
    ("tan", ANALYTICS),
    ("ter", "http://www.onvif.org/ver10/error"),
    ("xsi", "http://www.w3.org/2001/XMLSchema-instance"),
    ("xs", "http://www.w3.org/2001/XMLSchema"),
];

/// The prefix we write for a namespace.
pub(crate) fn prefix(space: &str) -> Option<&'static str> {
    PREFIXES
        .iter()
        .find(|(_, known)| *known == space)
        .map(|(prefix, _)| *prefix)
}

/// What a prefix means where nobody said it. `xml` is never declared.
pub(crate) fn usually(prefix: &str) -> Option<&'static str> {
    if prefix == "xml" {
        return Some("http://www.w3.org/XML/1998/namespace");
    }
    PREFIXES
        .iter()
        .find(|(known, _)| *known == prefix)
        .map(|(_, space)| *space)
}

/// `true` for a namespace of the standard, whatever its version, and of the
/// standards it stands on.
pub(crate) fn is_the_standards(space: &str) -> bool {
    [
        "http://www.onvif.org/",
        "http://docs.oasis-open.org/",
        "http://www.w3.org/",
        "http://schemas.xmlsoap.org/",
    ]
    .iter()
    .any(|start| space.starts_with(start))
}
