//! Where each property of ours lives in the standard.

use crate::op::{Op, Service};

/// Where a property of ours lives in the standard: this is the table that says
/// which field of theirs is which word of ours.
#[derive(Debug, PartialEq, Eq)]
pub struct Way {
    pub property: &'static str,
    /// The operations that change it.
    pub writes: &'static [Op],
    /// The questions that tell it, and tell afterwards whether it worked.
    pub reads: &'static [Op],
    /// Our field, and where it stands in the standard.
    pub fields: &'static [(&'static str, &'static str)],
}

/// Every property the standard has a place for.
pub const WAYS: &[Way] = &[
    Way {
        property: "name.device",
        writes: &[Op::SetHostname],
        reads: &[Op::GetHostname],
        fields: &[("text", "HostnameInformation.Name")],
    },
    Way {
        property: "name.channel",
        writes: &[Op::SetOSD, Op::CreateOSD],
        reads: &[Op::GetOSDs],
        fields: &[("text", "OSD.TextString.PlainText of the first plain text")],
    },
    Way {
        property: "text.name",
        writes: &[Op::SetOSD, Op::DeleteOSD],
        reads: &[Op::GetOSDs],
        fields: &[
            ("enabled", "whether the OSD is there"),
            ("left", "OSD.Position.Pos.x"),
            ("top", "OSD.Position.Pos.y"),
        ],
    },
    Way {
        property: "text.clock",
        writes: &[Op::SetOSD, Op::CreateOSD, Op::DeleteOSD],
        reads: &[Op::GetOSDs],
        fields: &[
            ("enabled", "whether an OSD of the type DateAndTime is there"),
            ("left", "OSD.Position.Pos.x"),
            ("top", "OSD.Position.Pos.y"),
            ("week_day", "dddd in OSD.TextString.DateFormat"),
        ],
    },
    Way {
        property: "text.own",
        writes: &[Op::SetOSD, Op::CreateOSD, Op::DeleteOSD],
        reads: &[Op::GetOSDs],
        fields: &[
            ("enabled", "whether the OSD is there"),
            ("text", "OSD.TextString.PlainText"),
            ("left", "OSD.Position.Pos.x"),
            ("top", "OSD.Position.Pos.y"),
        ],
    },
    Way {
        property: "network.ipv4",
        writes: &[
            Op::SetDNS,
            Op::SetNetworkDefaultGateway,
            Op::SetNetworkInterfaces,
        ],
        reads: &[
            Op::GetNetworkInterfaces,
            Op::GetNetworkDefaultGateway,
            Op::GetDNS,
        ],
        fields: &[
            ("dhcp", "NetworkInterfaces.IPv4.Config.DHCP"),
            ("address", "NetworkInterfaces.IPv4.Config.Manual[0].Address"),
            (
                "prefix",
                "NetworkInterfaces.IPv4.Config.Manual[0].PrefixLength",
            ),
            ("gateway", "NetworkGateway.IPv4Address[0]"),
            ("dns1", "DNSInformation.DNSManual[0].IPv4Address"),
            ("dns2", "DNSInformation.DNSManual[1].IPv4Address"),
        ],
    },
    Way {
        property: "network.ports",
        writes: &[Op::SetNetworkProtocols],
        reads: &[Op::GetNetworkProtocols],
        fields: &[
            ("http", "NetworkProtocols[Name=HTTP].Port[0]"),
            ("https", "NetworkProtocols[Name=HTTPS].Port[0]"),
            ("rtsp", "NetworkProtocols[Name=RTSP].Port[0]"),
        ],
    },
    Way {
        property: "network.allow",
        writes: &[Op::SetIPAddressFilter],
        reads: &[Op::GetIPAddressFilter],
        fields: &[
            ("enabled", "whether IPAddressFilter.IPv4Address has entries"),
            ("kind", "IPAddressFilter.Type"),
            ("only", "IPAddressFilter.IPv4Address[] with the type Allow"),
            ("never", "IPAddressFilter.IPv4Address[] with the type Deny"),
        ],
    },
    Way {
        property: "network.search",
        writes: &[Op::SetDiscoveryMode],
        reads: &[Op::GetDiscoveryMode],
        fields: &[("enabled", "DiscoveryMode")],
    },
    Way {
        property: "time.source",
        writes: &[Op::SetNTP, Op::SetSystemDateAndTime],
        reads: &[Op::GetNTP, Op::GetSystemDateAndTime],
        fields: &[
            ("kind", "SystemDateAndTime.DateTimeType"),
            (
                "server",
                "NTPInformation.NTPManual[0].IPv4Address, IPv6Address or DNSname",
            ),
        ],
    },
    Way {
        property: "time.zone",
        writes: &[Op::SetSystemDateAndTime],
        reads: &[Op::GetSystemDateAndTime],
        fields: &[(
            "offset_min",
            "SystemDateAndTime.TimeZone.TZ, its first half",
        )],
    },
    Way {
        property: "time.summer",
        writes: &[Op::SetSystemDateAndTime],
        reads: &[Op::GetSystemDateAndTime],
        fields: &[
            ("enabled", "SystemDateAndTime.DaylightSavings"),
            (
                "shift_min",
                "SystemDateAndTime.TimeZone.TZ, its second half",
            ),
            ("from_month", "the same"),
            ("from_week", "the same"),
            ("from_day", "the same"),
            ("from_hour", "the same"),
            ("to_month", "the same"),
            ("to_week", "the same"),
            ("to_day", "the same"),
            ("to_hour", "the same"),
        ],
    },
    Way {
        property: "time.now",
        writes: &[Op::SetSystemDateAndTime],
        reads: &[Op::GetSystemDateAndTime],
        fields: &[("now", "SystemDateAndTime.UTCDateTime")],
    },
    Way {
        property: "video.main",
        writes: &[Op::SetVideoEncoderConfiguration],
        reads: &[
            Op::GetVideoEncoderConfigurations,
            Op::GetVideoEncoderConfigurationOptions,
        ],
        fields: ENCODER,
    },
    Way {
        property: "video.light",
        writes: &[Op::SetVideoEncoderConfiguration],
        reads: &[
            Op::GetVideoEncoderConfigurations,
            Op::GetVideoEncoderConfigurationOptions,
        ],
        fields: ENCODER,
    },
    Way {
        property: "picture.look",
        writes: &[Op::SetImagingSettings],
        reads: &[Op::GetImagingSettings, Op::GetImagingOptions],
        fields: &[
            ("brightness", "ImagingSettings.Brightness"),
            ("contrast", "ImagingSettings.Contrast"),
            ("saturation", "ImagingSettings.ColorSaturation"),
        ],
    },
    Way {
        property: "picture.sharp",
        writes: &[Op::SetImagingSettings],
        reads: &[Op::GetImagingSettings, Op::GetImagingOptions],
        fields: &[
            ("sharpness", "ImagingSettings.Sharpness"),
            (
                "noise",
                "ImagingSettings.Extension.Extension.Extension.NoiseReduction.Level",
            ),
        ],
    },
    Way {
        property: "picture.backlight",
        writes: &[Op::SetImagingSettings],
        reads: &[Op::GetImagingSettings, Op::GetImagingOptions],
        fields: &[
            (
                "mode",
                "ImagingSettings.BacklightCompensation.Mode and .WideDynamicRange.Mode",
            ),
            ("level", "the Level of whichever of the two is on"),
        ],
    },
    Way {
        property: "picture.exposure",
        writes: &[Op::SetImagingSettings],
        reads: &[Op::GetImagingSettings, Op::GetImagingOptions],
        fields: &[
            ("mode", "ImagingSettings.Exposure.Mode"),
            ("shortest_ms", "ImagingSettings.Exposure.MinExposureTime"),
            ("longest_ms", "ImagingSettings.Exposure.MaxExposureTime"),
            ("gain_max", "ImagingSettings.Exposure.MaxGain"),
        ],
    },
    Way {
        property: "picture.daynight",
        writes: &[Op::SetImagingSettings],
        reads: &[Op::GetImagingSettings, Op::GetImagingOptions],
        fields: &[
            ("mode", "ImagingSettings.IrCutFilter"),
            (
                "delay_s",
                "ImagingSettings.Extension.Extension.IrCutFilterAutoAdjustment.ResponseTime",
            ),
        ],
    },
    Way {
        property: "picture.turn",
        writes: &[Op::SetVideoSourceConfiguration],
        reads: &[
            Op::GetVideoSourceConfigurations,
            Op::GetVideoSourceConfigurationOptions,
        ],
        fields: &[("turn", "Configuration.Extension.Rotate")],
    },
    Way {
        property: "picture.masks",
        writes: &[Op::SetMask, Op::CreateMask, Op::DeleteMask],
        reads: &[Op::GetMasks],
        fields: &[
            ("enabled", "Mask.Enabled"),
            ("left", "the smallest x of Mask.Polygon"),
            ("top", "the largest y of Mask.Polygon"),
            ("right", "the largest x of Mask.Polygon"),
            ("bottom", "the smallest y of Mask.Polygon"),
        ],
    },
];

const ENCODER: &[(&str, &str)] = &[
    ("codec", "Configuration.Encoding"),
    ("width", "Configuration.Resolution.Width"),
    ("height", "Configuration.Resolution.Height"),
    ("fps", "Configuration.RateControl.FrameRateLimit"),
    ("kbps", "Configuration.RateControl.BitrateLimit"),
    ("rate", "Configuration.RateControl.ConstantBitRate"),
    ("quality", "Configuration.Quality"),
    ("key_every", "Configuration.GovLength"),
];

impl Way {
    pub fn of(property: &str) -> Option<&'static Way> {
        WAYS.iter().find(|way| way.property == property)
    }

    /// The same property is told and written by the newer media service where
    /// the device has it; these are its operations.
    pub fn newer(op: Op) -> Option<Op> {
        op.twin().filter(|twin| twin.service() == Service::Media2)
    }
}
