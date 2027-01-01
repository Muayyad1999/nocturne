//! What a camera says about its stream before the first packet (SDP, RFC
//! 8866), read as cameras write it: any line can be missing, doubled or
//! misshapen, and what cannot be read is passed over.

/// Sections of one description that are looked at. A camera has two to four, a
/// recorder with the lenses of a whole camera in one stream under ten.
const MAX_SECTIONS: usize = 16;
/// Codings a section may offer.
const MAX_FORMATS: usize = 16;
/// Parameters of one coding.
const MAX_PARAMETERS: usize = 64;

/// The whole description.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Announcement {
    /// `s=`, in the camera's words.
    pub(crate) name: String,
    /// What is asked for to play all of it.
    pub(crate) control: Option<String>,
    pub(crate) sections: Vec<Section>,
}

/// One track.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Section {
    pub(crate) media: Media,
    pub(crate) control: Option<String>,
    pub(crate) formats: Vec<Format>,
    /// Written from our side: here *we* send (ONVIF Streaming, 5.3).
    pub(crate) talk: bool,
    pub(crate) fps: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Media {
    Video,
    Audio,
    Application,
    Other,
}

/// One way the track may be coded.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Format {
    /// The payload type.
    pub(crate) number: u8,
    /// Its name in capitals: `H264`, `PCMA`.
    pub(crate) name: String,
    /// Ticks a second of its timestamps; never 0.
    pub(crate) clock: u32,
    pub(crate) channels: u8,
    /// Names in small letters.
    parameters: Vec<(String, String)>,
}

impl Format {
    /// The parameter of this name, given in small letters.
    pub(crate) fn parameter(&self, name: &str) -> Option<&str> {
        self.parameters
            .iter()
            .find(|(known, _)| known == name)
            .map(|(_, value)| value.as_str())
    }

    /// Payload types with a meaning of their own (RFC 3551, tables 4 and 5).
    fn fixed(number: u8) -> Option<Self> {
        let (name, clock, channels) = match number {
            0 => ("PCMU", 8000, 1),
            4 => ("G723", 8000, 1),
            8 => ("PCMA", 8000, 1),
            // Its clock runs at half its sample rate, by an old mistake that
            // became the standard.
            9 => ("G722", 8000, 1),
            10 => ("L16", 44_100, 2),
            11 => ("L16", 44_100, 1),
            14 => ("MPA", 90_000, 1),
            15 => ("G728", 8000, 1),
            18 => ("G729", 8000, 1),
            26 => ("JPEG", 90_000, 1),
            32 => ("MPV", 90_000, 1),
            33 => ("MP2T", 90_000, 1),
            _ => return None,
        };
        Some(Self {
            number,
            name: name.to_owned(),
            clock,
            channels,
            parameters: Vec::new(),
        })
    }
}

impl Announcement {
    /// `None` when not one section is in it.
    pub(crate) fn read(text: &[u8]) -> Option<Self> {
        let text = String::from_utf8_lossy(text);
        let mut all = Self::default();
        let mut skipping = false;
        for line in text.split(['\r', '\n']) {
            let Some((kind, value)) = line.trim().split_once('=') else {
                continue;
            };
            let value = value.trim();
            match kind.trim() {
                "m" => {
                    skipping = all.sections.len() >= MAX_SECTIONS;
                    if !skipping {
                        all.sections.push(Section::new(value));
                    }
                }
                "s" if all.sections.is_empty() => value.clone_into(&mut all.name),
                "a" if !skipping => match all.sections.last_mut() {
                    Some(section) => section.attribute(value),
                    None => {
                        if let Some(control) = value.strip_prefix("control:") {
                            all.control = Some(control.trim().to_owned());
                        }
                    }
                },
                _ => {}
            }
        }
        for section in &mut all.sections {
            section.formats.retain(|format| !format.name.is_empty());
        }
        // Nobody sends pictures to a camera: one that writes so at its pictures
        // means itself, and then the word says nothing of its sound either.
        let sends = |section: &Section| section.media == Media::Video && section.talk;
        if all.sections.iter().any(sends) {
            all.sections.iter_mut().for_each(|one| one.talk = false);
        }
        (!all.sections.is_empty()).then_some(all)
    }
}

impl Section {
    /// `video 0 RTP/AVP 96`.
    fn new(line: &str) -> Self {
        let mut words = line.split_whitespace();
        let media = match words.next().unwrap_or_default() {
            "video" => Media::Video,
            "audio" => Media::Audio,
            "application" => Media::Application,
            _ => Media::Other,
        };
        let formats = words
            .skip(2)
            .filter_map(|word| word.parse().ok())
            .filter(|&number: &u8| number < 128)
            .take(MAX_FORMATS)
            .map(|number| {
                Format::fixed(number).unwrap_or(Format {
                    number,
                    // Named by the line that explains it; without one it stays
                    // empty and is thrown away.
                    name: String::new(),
                    clock: 90_000,
                    channels: 1,
                    parameters: Vec::new(),
                })
            })
            .collect();
        Self {
            media,
            control: None,
            formats,
            talk: false,
            fps: None,
        }
    }

    fn attribute(&mut self, line: &str) {
        let (name, value) = line.split_once(':').unwrap_or((line, ""));
        let value = value.trim();
        match name.trim() {
            "control" => self.control = Some(value.to_owned()),
            "sendonly" => self.talk = true,
            "recvonly" | "sendrecv" => self.talk = false,
            "framerate" | "x-framerate" => {
                let fps = value.parse().ok();
                self.fps = fps.filter(|fps| (0.1..=1000.0).contains(fps)).or(self.fps);
            }
            "rtpmap" => self.named(value),
            "fmtp" => {
                let Some((number, rest)) = value.split_once(char::is_whitespace) else {
                    return;
                };
                let Some(format) = number
                    .parse()
                    .ok()
                    .and_then(|number| self.formats.iter_mut().find(|f| f.number == number))
                else {
                    return;
                };
                let parameters = rest.split(';').filter_map(|parameter| {
                    let parameter = parameter.trim();
                    let (name, value) = parameter.split_once('=').unwrap_or((parameter, ""));
                    let name = name.trim().to_ascii_lowercase();
                    (!name.is_empty()).then(|| (name, value.trim().to_owned()))
                });
                let room = MAX_PARAMETERS.saturating_sub(format.parameters.len());
                format.parameters.extend(parameters.take(room));
            }
            _ => {}
        }
    }

    /// `96 H264/90000`, `97 MPEG4-GENERIC/48000/2`.
    fn named(&mut self, value: &str) {
        let Some((number, rest)) = value.split_once(char::is_whitespace) else {
            return;
        };
        let Some(number) = number.parse().ok().filter(|&number: &u8| number < 128) else {
            return;
        };
        let mut parts = rest.trim().split('/').map(str::trim);
        let name = parts.next().unwrap_or_default().to_ascii_uppercase();
        let said = |part: Option<&str>| part.and_then(|part| part.parse().ok());
        let clock: Option<u32> = said(parts.next());
        let channels: Option<u32> = said(parts.next());
        // A clock of 0, or none: pictures always run at 90,000, and G.711 has
        // had 8,000 since 1972.
        let usual = match self.media {
            Media::Audio => 8000,
            _ => 90_000,
        };
        let new = Format {
            number,
            name,
            clock: clock.filter(|&clock| clock > 0).unwrap_or(usual),
            channels: channels.map_or(1, |channels| channels.clamp(1, 8) as u8),
            parameters: Vec::new(),
        };
        if let Some(known) = self.formats.iter_mut().find(|f| f.number == number) {
            let parameters = std::mem::take(&mut known.parameters);
            *known = Format { parameters, ..new };
        } else if self.formats.len() < MAX_FORMATS {
            // Some name a number the line above did not list.
            self.formats.push(new);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(section: &Section) -> Vec<(u8, &str, u32, u8)> {
        let formats = section.formats.iter();
        formats
            .map(|f| (f.number, f.name.as_str(), f.clock, f.channels))
            .collect()
    }

    /// Descriptions recorded from cameras of several makers, in the tests of
    /// the retina project (MIT, `tests/LICENSE-retina.txt`). The addresses in
    /// them were changed there, and the serial number of one here.
    #[test]
    fn descriptions_recorded_from_cameras_are_read_as_they_are() {
        // Parameters before their coding is named, letters of any size, two
        // sections of sound with one number, an empty list of parameters.
        let console = Announcement::read(
            b"v=0\r\no=- 221 0 IN IP4 192.168.0.1\r\ns=020000000001_0\r\nt=0 0\r\n\
              a=recvonly\r\na=control:*\r\na=range:npt=now-\r\n\
              m=audio 0 RTP/AVP 96\r\na=recvonly\r\na=rtpmap:96 mpeg4-generic/48000/1\r\n\
              a=control:trackID=0\r\na=fmtp:96 streamtype=5; profile-level-id=15; \
              mode=AAC-hbr; config=1188; SizeLength=13; IndexLength=3; IndexDeltaLength=3;\r\n\
              m=audio 0 RTP/AVP 96\r\na=recvonly\r\na=rtpmap:96 opus/48000/2\r\n\
              a=control:trackID=1\r\na=fmtp:96\r\n\
              m=video 0 RTP/AVP 97\r\na=recvonly\r\na=control:trackID=2\r\n\
              a=rtpmap:97 H264/90000\r\na=fmtp:97 profile-level-id=4d402a; \
              packetization-mode=1; sprop-parameter-sets=Z01AKo2NQDwBE/LgLcBAQFAAAD6AABX5CdoIhGo=,aO44gA==\r\n",
        )
        .unwrap();
        assert_eq!(console.control.as_deref(), Some("*"));
        assert_eq!(console.name, "020000000001_0");
        let [aac, opus, video] = &console.sections[..] else {
            panic!("{console:?}")
        };
        assert_eq!(names(aac), [(96, "MPEG4-GENERIC", 48_000, 1)]);
        assert_eq!(aac.formats[0].parameter("config"), Some("1188"));
        assert_eq!(aac.formats[0].parameter("sizelength"), Some("13"));
        assert_eq!(names(opus), [(96, "OPUS", 48_000, 2)]);
        assert_eq!(names(video), [(97, "H264", 90_000, 1)]);
        assert_eq!(
            video.formats[0].parameter("sprop-parameter-sets"),
            Some("Z01AKo2NQDwBE/LgLcBAQFAAAD6AABX5CdoIhGo=,aO44gA=="),
            "what follows the first sign of equality is the value"
        );

        // A media line of no known form, whose number only the next line
        // knows, and a fixed number without a name.
        let own = Announcement::read(
            b"v=0\no=- 14665860 31787219 1 IN IP4 192.168.2.29\ns=x\nt=0 0\n\
              m=video 0 RTP/AVP 96\nb=AS:4096\na=control:track1\na=rtpmap:96 H265/90000\n\
              m=audio 0 RTP/AVP 8\t \na=control:track2\n\
              m=application/OWN 0 RTP/AVP smart/1/90000\na=rtpmap:95 OWN/90000\na=control:track3\n",
        )
        .unwrap();
        assert_eq!(own.sections[1].media, Media::Audio);
        assert_eq!(names(&own.sections[1]), [(8, "PCMA", 8000, 1)]);
        assert_eq!(own.sections[2].media, Media::Other);
        assert_eq!(names(&own.sections[2]), [(95, "OWN", 90_000, 1)]);

        // The rate once unreadable and once right, a space behind the clock.
        let rate = Announcement::read(
            b"v=0\ns=RTSP Session\nm=video 0 RTP/AVP 96\na=rtpmap:96 H264/90000 \n\
              a=framerate:0S\na=framerate:25\na=control:trackID=3\n",
        )
        .unwrap();
        assert_eq!(rate.sections[0].fps, Some(25.0));
        assert_eq!(names(&rate.sections[0]), [(96, "H264", 90_000, 1)]);
    }

    #[test]
    fn a_camera_that_says_of_itself_that_it_only_sends_is_still_watched() {
        let own = Announcement::read(
            b"m=video 0 RTP/AVP 26\na=sendonly\nm=audio 0 RTP/AVP 8\na=sendonly\n",
        )
        .unwrap();
        assert!(own.sections.iter().all(|section| !section.talk), "{own:?}");
    }

    #[test]
    fn where_we_speak_is_a_section_of_its_own() {
        let talk = Announcement::read(
            b"m=audio 0 RTP/AVP 0\na=control:rtsp://192.168.0.1/audio\na=recvonly\n\
              m=audio 0 RTP/AVP 0 97 98 99 100\na=control:rtsp://192.168.0.1/audioback\n\
              a=rtpmap:0 PCMU/8000\na=rtpmap:97 G726-16/8000\na=rtpmap:99 G726-32/8000\n\
              a=sendonly\n",
        )
        .unwrap();
        assert_eq!(
            talk.sections.iter().map(|s| s.talk).collect::<Vec<_>>(),
            [false, true]
        );
        // 98 and 100 are never explained: nobody knows what they are.
        assert_eq!(
            names(&talk.sections[1]),
            [
                (0, "PCMU", 8000, 1),
                (97, "G726-16", 8000, 1),
                (99, "G726-32", 8000, 1)
            ]
        );
    }

    #[test]
    fn a_missing_clock_is_the_usual_one() {
        let read = |line: &str| {
            let text = format!("m={line}");
            names(&Announcement::read(text.as_bytes()).unwrap().sections[0])[0].2
        };
        assert_eq!(read("video 0 RTP/AVP 96\na=rtpmap:96 H264/0"), 90_000);
        assert_eq!(read("video 0 RTP/AVP 96\na=rtpmap:96 H264"), 90_000);
        assert_eq!(read("audio 0 RTP/AVP 97\na=rtpmap:97 PCMA/"), 8000);
        assert_eq!(read("audio 0 RTP/AVP 97\na=rtpmap:97 PCMA/16000"), 16_000);
    }

    #[test]
    fn a_description_without_end_is_read_up_to_its_limits() {
        assert_eq!(Announcement::read(b"v=0\r\ns=nothing\r\n"), None);
        assert_eq!(Announcement::read(b""), None);
        let mut many = String::new();
        for number in 0..1000 {
            many.push_str("m=video 0 RTP/AVP");
            (0..200).for_each(|n| many.push_str(&format!(" {n}")));
            many.push_str(&format!("\na=rtpmap:{} H264/90000\n", number % 128));
            many.push_str("a=fmtp:0 ");
            (0..500).for_each(|n| many.push_str(&format!("p{n}=1;")));
            many.push('\n');
        }
        let read = Announcement::read(many.as_bytes()).unwrap();
        assert_eq!(read.sections.len(), MAX_SECTIONS);
        for section in &read.sections {
            assert!(section.formats.len() <= MAX_FORMATS);
            assert!(section.formats[0].parameters.len() <= MAX_PARAMETERS);
        }
    }
}
