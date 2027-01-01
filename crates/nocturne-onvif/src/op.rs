//! The operations of the standard this crate knows: which service answers
//! each, what it does to the device, and which question reads back what it
//! wrote.
//!
//! Every one of them is the same `POST` to the same few addresses, so a rule
//! about request lines, which is how the makers' own interfaces are held in
//! check, sees no difference between reading the time and wiping a camera.
//! The class stands here instead, and [`question`](crate::question) refuses to
//! write a request whose class the [`Purpose`] does not allow.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::ns;

/// What an operation does to the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    /// Looks and leaves everything as it was. Waiting for events is this too.
    Read,
    /// Does something now that is over when the power is off: moves, focuses,
    /// switches a relay.
    Use,
    /// Is still true after the device was switched off and on.
    Change,
    /// Interrupts the picture and the recording: a restart.
    Disruptive,
    /// Cannot be taken back: factory state, firmware.
    Dangerous,
}

impl fmt::Display for Class {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Class::Read => "read",
            Class::Use => "use",
            Class::Change => "change",
            Class::Disruptive => "disruptive",
            Class::Dangerous => "dangerous",
        })
    }
}

/// What the caller is here for. Whoever reads cannot change, by construction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    Read,
    Use,
    /// For the change engine, after a person approved it.
    Change,
}

impl Purpose {
    pub fn allows(self, class: Class) -> bool {
        match self {
            Purpose::Read => class == Class::Read,
            Purpose::Use => class <= Class::Use,
            // Not `Use`: a change that also moves the dome is a mistake in
            // the plan. Reading is part of every change.
            Purpose::Change => class != Class::Use,
        }
    }
}

impl fmt::Display for Purpose {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Purpose::Read => "reading",
            Purpose::Use => "use",
            Purpose::Change => "a change",
        })
    }
}

/// A service of the standard. A device lists the ones it has, each with its
/// address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Service {
    Device,
    /// The older media service, which cannot say H.265.
    Media,
    Media2,
    Imaging,
    Ptz,
    Events,
    Search,
    Replay,
    /// Known, so that a device's list of services can be read; nothing here
    /// asks it anything.
    Recording,
    DeviceIo,
    Analytics,
}

impl Service {
    pub const ALL: [Service; 11] = [
        Service::Device,
        Service::Media,
        Service::Media2,
        Service::Imaging,
        Service::Ptz,
        Service::Events,
        Service::Search,
        Service::Replay,
        Service::Recording,
        Service::DeviceIo,
        Service::Analytics,
    ];

    /// The namespace that names it.
    pub fn space(self) -> &'static str {
        match self {
            Service::Device => ns::DEVICE,
            Service::Media => ns::MEDIA,
            Service::Media2 => ns::MEDIA2,
            Service::Imaging => ns::IMAGING,
            Service::Ptz => ns::PTZ,
            Service::Events => ns::EVENTS,
            Service::Search => ns::SEARCH,
            Service::Replay => ns::REPLAY,
            Service::Recording => ns::RECORDING,
            Service::DeviceIo => ns::DEVICE_IO,
            Service::Analytics => ns::ANALYTICS,
        }
    }

    /// The service a device means by a namespace. Versions between the ones
    /// we write have been seen (`ver10/ptz`), letter case and a slash at the
    /// end too; only for media does the version make a different service.
    pub fn of(space: &str) -> Option<Service> {
        let plain = |s: &str| s.trim().trim_end_matches('/').to_ascii_lowercase();
        let asked = plain(space);
        if let Some(service) = Service::ALL.into_iter().find(|s| plain(s.space()) == asked) {
            return Some(service);
        }
        let rest = asked.strip_prefix("http://www.onvif.org/")?;
        let (_, rest) = rest.split_once('/')?;
        // `ptz/wsdl`, and not `wsdl` alone, in which all of them end.
        if !rest.contains('/') {
            return None;
        }
        Service::ALL
            .into_iter()
            .filter(|s| !matches!(s, Service::Media | Service::Media2))
            .find(|s| plain(s.space()).ends_with(&format!("/{rest}")))
    }

    /// What a person calls it.
    pub fn title(self) -> &'static str {
        match self {
            Service::Device => "device",
            Service::Media => "media",
            Service::Media2 => "media 2",
            Service::Imaging => "imaging",
            Service::Ptz => "PTZ",
            Service::Events => "events",
            Service::Search => "recording search",
            Service::Replay => "replay",
            Service::Recording => "recording",
            Service::DeviceIo => "inputs and outputs",
            Service::Analytics => "analytics",
        }
    }
}

macro_rules! operations {
    ($( $(#[$doc:meta])* $op:ident $element:literal $service:ident $class:ident [$($flag:ident)*] $(=> $back:ident)? ;)*) => {
        /// One operation of the standard.
        ///
        /// The names are the standard's. Where two services have one of the
        /// same name the second carries a mark: `2` for the newer media
        /// service, a word for the others.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        pub enum Op {
            $( $(#[$doc])* $op, )*
        }

        const TABLE: &[Row] = &[
            $( Row {
                op: Op::$op,
                element: $element,
                service: Service::$service,
                class: Class::$class,
                flags: &[$(Flag::$flag),*],
                reads_back: operations!(@back $($back)?),
            }, )*
        ];
    };
    (@back) => { None };
    (@back $back:ident) => { Some(Op::$back) };
}

struct Row {
    op: Op,
    element: &'static str,
    service: Service,
    class: Class,
    flags: &'static [Flag],
    reads_back: Option<Op>,
}

#[derive(PartialEq)]
#[allow(non_camel_case_types)] // read as words in the table below
enum Flag {
    /// The standard answers it without a login (its access class PRE_AUTH).
    open,
    /// A device type's file may name it.
    listed,
    /// It goes to the address a pull point gave, not to a service.
    at_pull_point,
}

operations! {
    // ------------------------------------------------------------- device
    GetSystemDateAndTime "GetSystemDateAndTime" Device Read [open listed];
    GetServices "GetServices" Device Read [open listed];
    /// What devices had before they listed their services.
    GetCapabilities "GetCapabilities" Device Read [open];
    GetServiceCapabilities "GetServiceCapabilities" Device Read [open];
    GetEndpointReference "GetEndpointReference" Device Read [open];
    GetHostname "GetHostname" Device Read [open listed];
    GetDeviceInformation "GetDeviceInformation" Device Read [listed];
    GetScopes "GetScopes" Device Read [];
    GetNetworkInterfaces "GetNetworkInterfaces" Device Read [listed];
    GetNetworkDefaultGateway "GetNetworkDefaultGateway" Device Read [listed];
    GetDNS "GetDNS" Device Read [listed];
    GetNetworkProtocols "GetNetworkProtocols" Device Read [listed];
    GetIPAddressFilter "GetIPAddressFilter" Device Read [listed];
    GetDiscoveryMode "GetDiscoveryMode" Device Read [listed];
    GetNTP "GetNTP" Device Read [listed];
    GetUsers "GetUsers" Device Read [listed];
    GetRelayOutputs "GetRelayOutputs" Device Read [];
    SetHostname "SetHostname" Device Change [listed] => GetHostname;
    SetDNS "SetDNS" Device Change [listed] => GetDNS;
    SetNetworkDefaultGateway "SetNetworkDefaultGateway" Device Change [listed] => GetNetworkDefaultGateway;
    SetNetworkInterfaces "SetNetworkInterfaces" Device Change [listed] => GetNetworkInterfaces;
    SetNetworkProtocols "SetNetworkProtocols" Device Change [listed] => GetNetworkProtocols;
    SetIPAddressFilter "SetIPAddressFilter" Device Change [listed] => GetIPAddressFilter;
    SetDiscoveryMode "SetDiscoveryMode" Device Change [listed] => GetDiscoveryMode;
    SetNTP "SetNTP" Device Change [listed] => GetNTP;
    SetSystemDateAndTime "SetSystemDateAndTime" Device Change [listed] => GetSystemDateAndTime;
    SetUser "SetUser" Device Change [listed] => GetUsers;
    CreateUsers "CreateUsers" Device Change [listed] => GetUsers;
    DeleteUsers "DeleteUsers" Device Change [listed] => GetUsers;
    /// The standard has no question that tells a relay's state; only its
    /// event does.
    SetRelayOutputState "SetRelayOutputState" Device Use [listed];
    SystemReboot "SystemReboot" Device Disruptive [listed];
    SetSystemFactoryDefault "SetSystemFactoryDefault" Device Dangerous [listed];
    StartFirmwareUpgrade "StartFirmwareUpgrade" Device Dangerous [listed] => GetDeviceInformation;

    // -------------------------------------------------------------- media
    GetVideoSources "GetVideoSources" Media Read [listed];
    GetProfiles "GetProfiles" Media Read [listed];
    GetVideoSourceConfigurations "GetVideoSourceConfigurations" Media Read [listed];
    GetVideoSourceConfigurationOptions "GetVideoSourceConfigurationOptions" Media Read [];
    SetVideoSourceConfiguration "SetVideoSourceConfiguration" Media Change [listed] => GetVideoSourceConfigurations;
    GetVideoEncoderConfigurations "GetVideoEncoderConfigurations" Media Read [listed];
    GetVideoEncoderConfigurationOptions "GetVideoEncoderConfigurationOptions" Media Read [listed];
    SetVideoEncoderConfiguration "SetVideoEncoderConfiguration" Media Change [listed] => GetVideoEncoderConfigurations;
    GetStreamUri "GetStreamUri" Media Read [listed];
    GetSnapshotUri "GetSnapshotUri" Media Read [listed];
    GetOSDs "GetOSDs" Media Read [listed];
    GetOSDOptions "GetOSDOptions" Media Read [];
    SetOSD "SetOSD" Media Change [listed] => GetOSDs;
    CreateOSD "CreateOSD" Media Change [] => GetOSDs;
    DeleteOSD "DeleteOSD" Media Change [] => GetOSDs;
    /// A whole picture now, on every stream of a profile.
    SetSynchronizationPoint "SetSynchronizationPoint" Media Use [listed];

    GetServiceCapabilities2 "GetServiceCapabilities" Media2 Read [open];
    GetProfiles2 "GetProfiles" Media2 Read [];
    GetVideoSourceConfigurations2 "GetVideoSourceConfigurations" Media2 Read [];
    GetVideoSourceConfigurationOptions2 "GetVideoSourceConfigurationOptions" Media2 Read [];
    SetVideoSourceConfiguration2 "SetVideoSourceConfiguration" Media2 Change [] => GetVideoSourceConfigurations2;
    GetVideoEncoderConfigurations2 "GetVideoEncoderConfigurations" Media2 Read [];
    GetVideoEncoderConfigurationOptions2 "GetVideoEncoderConfigurationOptions" Media2 Read [];
    SetVideoEncoderConfiguration2 "SetVideoEncoderConfiguration" Media2 Change [] => GetVideoEncoderConfigurations2;
    GetStreamUri2 "GetStreamUri" Media2 Read [];
    GetSnapshotUri2 "GetSnapshotUri" Media2 Read [];
    GetOSDs2 "GetOSDs" Media2 Read [];
    GetOSDOptions2 "GetOSDOptions" Media2 Read [];
    SetOSD2 "SetOSD" Media2 Change [] => GetOSDs2;
    CreateOSD2 "CreateOSD" Media2 Change [] => GetOSDs2;
    DeleteOSD2 "DeleteOSD" Media2 Change [] => GetOSDs2;
    GetMasks "GetMasks" Media2 Read [listed];
    GetMaskOptions "GetMaskOptions" Media2 Read [];
    SetMask "SetMask" Media2 Change [listed] => GetMasks;
    CreateMask "CreateMask" Media2 Change [] => GetMasks;
    DeleteMask "DeleteMask" Media2 Change [] => GetMasks;
    SetSynchronizationPoint2 "SetSynchronizationPoint" Media2 Use [];

    // ------------------------------------------------- picture and motors
    GetImagingSettings "GetImagingSettings" Imaging Read [listed];
    GetImagingOptions "GetOptions" Imaging Read [];
    SetImagingSettings "SetImagingSettings" Imaging Change [listed] => GetImagingSettings;
    GetMoveOptions "GetMoveOptions" Imaging Read [];
    GetFocusStatus "GetStatus" Imaging Read [];
    /// The focus motor. The dome is [`ContinuousMove`](Op::ContinuousMove).
    Move "Move" Imaging Use [listed] => GetFocusStatus;
    StopFocus "Stop" Imaging Use [] => GetFocusStatus;

    GetNodes "GetNodes" Ptz Read [];
    GetPtzOptions "GetConfigurationOptions" Ptz Read [];
    GetPtzStatus "GetStatus" Ptz Read [];
    GetPresets "GetPresets" Ptz Read [listed];
    ContinuousMove "ContinuousMove" Ptz Use [listed] => GetPtzStatus;
    AbsoluteMove "AbsoluteMove" Ptz Use [] => GetPtzStatus;
    Stop "Stop" Ptz Use [listed] => GetPtzStatus;
    GotoPreset "GotoPreset" Ptz Use [listed] => GetPtzStatus;
    SetPreset "SetPreset" Ptz Change [listed] => GetPresets;
    RemovePreset "RemovePreset" Ptz Change [listed] => GetPresets;

    // ------------------------------------------------------------- events
    /// `PullPoint` in a device type's file: the whole of listening, which
    /// begins with this request.
    PullPoint "CreatePullPointSubscription" Events Read [listed];
    GetEventProperties "GetEventProperties" Events Read [];
    PullMessages "PullMessages" Events Read [at_pull_point];
    /// The state of everything once more, after a gap.
    SyncPullPoint "SetSynchronizationPoint" Events Read [at_pull_point];
    Renew "Renew" Events Read [at_pull_point];
    Unsubscribe "Unsubscribe" Events Read [at_pull_point];

    // --------------------------------------------------------- recordings
    GetRecordingSummary "GetRecordingSummary" Search Read [];
    FindRecordings "FindRecordings" Search Read [listed];
    GetRecordingSearchResults "GetRecordingSearchResults" Search Read [];
    FindEvents "FindEvents" Search Read [];
    GetEventSearchResults "GetEventSearchResults" Search Read [];
    EndSearch "EndSearch" Search Read [];
    GetReplayCapabilities "GetServiceCapabilities" Replay Read [open];
    GetReplayUri "GetReplayUri" Replay Read [listed];

    // --------------------------------------------------- inputs and rules
    GetDigitalInputs "GetDigitalInputs" DeviceIo Read [];
    GetRules "GetRules" Analytics Read [];
    GetAnalyticsModules "GetAnalyticsModules" Analytics Read [];
}

impl Op {
    fn row(self) -> &'static Row {
        // The rows stand in the order of the enum, because one macro makes both.
        &TABLE[self as usize]
    }

    /// Every operation.
    pub fn all() -> impl Iterator<Item = Op> {
        TABLE.iter().map(|row| row.op)
    }

    /// The operations a device type's file may name, by the name it uses.
    pub fn listed() -> impl Iterator<Item = Op> {
        Op::all().filter(|op| op.row().flags.contains(&Flag::listed))
    }

    /// The operation a device type's file means by a name.
    pub fn from_name(name: &str) -> Option<Op> {
        Op::listed().find(|op| op.name() == name)
    }

    /// The name in a device type's file and in every message to a person.
    pub fn name(self) -> &'static str {
        match self {
            Op::PullPoint => "PullPoint",
            _ => self.row().element,
        }
    }

    /// The name on the wire.
    pub(crate) fn element(self) -> &'static str {
        self.row().element
    }

    pub fn service(self) -> Service {
        self.row().service
    }

    pub fn class(self) -> Class {
        self.row().class
    }

    /// The question that tells whether this did what it said, by reading what
    /// it wrote. `None` where the standard has none, and for a read.
    pub fn reads_back(self) -> Option<Op> {
        self.row().reads_back
    }

    /// `true` where the standard wants an answer without a login.
    pub fn is_open(self) -> bool {
        self.row().flags.contains(&Flag::open)
    }

    /// `true` when it goes to the address a pull point gave.
    pub fn is_at_pull_point(self) -> bool {
        self.row().flags.contains(&Flag::at_pull_point)
    }

    /// `true` for the operations that carry an address in their header. Only
    /// these: a device has been seen refusing `Stop` because of it.
    pub(crate) fn is_addressed(self) -> bool {
        self.service() == Service::Events
    }

    /// The same operation of the older media service, or of the newer one.
    pub(crate) fn twin(self) -> Option<Op> {
        let (service, element) = (self.service(), self.element());
        let other = match service {
            Service::Media => Service::Media2,
            Service::Media2 => Service::Media,
            _ => return None,
        };
        Op::all().find(|op| op.service() == other && op.element() == element)
    }

    /// The action that goes with the request, to the letter of the standard:
    /// two services write it in a way of their own.
    pub fn action(self) -> String {
        let element = self.element();
        match self {
            Op::Renew | Op::Unsubscribe => {
                format!("http://docs.oasis-open.org/wsn/bw-2/SubscriptionManager/{element}Request")
            }
            Op::PullMessages | Op::SyncPullPoint => {
                format!("{}/PullPointSubscription/{element}Request", ns::EVENTS)
            }
            Op::PullPoint | Op::GetEventProperties => {
                format!("{}/EventPortType/{element}Request", ns::EVENTS)
            }
            // The namespace says deviceIO, the actions say deviceio.
            _ if self.service() == Service::DeviceIo => {
                format!("http://www.onvif.org/ver10/deviceio/wsdl/{element}")
            }
            _ => format!("{}/{element}", self.service().space()),
        }
    }
}

impl fmt::Display for Op {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}
