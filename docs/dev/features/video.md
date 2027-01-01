# Video without a codec (`nocturne-video`)

An engine: it takes a stream of a camera or a recorder apart into the pieces a
browser or a file can use, and writes and reads film files. It **never decodes
or encodes a camera's picture**; the browser of the person who looks does that.
It names no maker and no device, opens no socket, reads no clock for a stream
but the one of `tokio`, and knows nothing of the application. Connections are
handed in, so a stream can come through TLS, through a jump host or out of the
lab without anything here knowing.

| Part | Does |
|---|---|
| `rtsp/` | one session with one camera: sign in, set up, play, pause, stay, speak, go |
| `rtp`, `clock`, `unpack`, `pictures`, `sound`, `metadata` | packets to whole pictures, sound and documents, with their times |
| `h264`, `h265`, `jpeg` | what the sets and heads say: size, name for the decoder, records |
| `mp4` | clips: written in pieces, finished, repaired; any MP4 read back |
| `dav` | the files many recorders hand out, read |
| `camera` | a camera that is none (feature `camera`, ships: JPEG; feature `testing`, never ships: H.264 and H.265 too) |

Signing in is `nocturne_transport::digest` (`../spec-transport.md`), which HTTP
uses as well.

**What it was tried with.** ffmpeg 6.1.1 in both directions, and its own test
camera; and Chromium 159 on Linux, once and by hand (1 January 2027): WebCodecs
gave a picture for each H.264 unit before the next was handed to it, every JPEG
was drawn, AAC was heard, and a clip of H.264 played to its end and was found at
any second, as it grew (Media Source) and finished. **It shows no picture of a
clip made of JPEG, only the sound**, and that Chromium had no decoder for H.265.
So a page that plays a JPEG clip takes it apart with `mp4::Film` and draws the
pictures itself, as it does with the live ones. **No real camera, recorder or
file of one has been seen by this crate.** The only words of real ones in its
tests are a few answers, descriptions and one parameter set that the open
project `retina` recorded; each stands there with that source, and the licence
in `tests/LICENSE-retina.txt`. Where a rule below comes from what devices are
reported to do, it is a report.

## Contract

```rust
pub async fn open<S: AsyncRead + AsyncWrite + Send + 'static>(io: S, ask: Ask) -> Result<Session, Error>;
Ask { url: Address, login: Option<Login>, basic: Basic, tracks: Tracks, talk: bool, manners: Manners }
Address::take_apart(text) -> Result<(Address, Option<Login>), BadAddress>     // the login comes out and cannot stay in
Tracks { video, sound, metadata }                                             // what is not asked for is not set up
Manners { agent, keep_alive: GetParameter|Options, every_s, onvif_replay }
Play { from: Now|Npt(f64)|Clock{start, end?}, scale?, rate_control?, frames: All|Whole|WholeEvery(ms), at_once }
impl Session { tracks(); counts(); play(Play); pause(); next() -> Option<Result<Unit, Error>>; say(&[i16]); close() }
Unit { track, kind: Key|Picture|Sound|Metadata, stream_us, filmed?, gap_before?, behind?, description?, body }
Description { epoch, codec, name, record, own_record, width, height, fps?, rate, channels, reordered }
Error { Refused{realm}, OnlyBasic{realm}, NotAllowed, Full, NotFound, NotOffered(text), Elsewhere{ours, named}, TooLarge{width, height}, Silent, Closed, Garbled{lost} }

mp4::Pieces::{new(Start, &Description, Option<&Description>), head, push(&Unit) -> Pushed::{Taken(bytes)|LeftOut|Another}, rest}
mp4::Clip::{begin(file, Start, &Description, Option<&Description>), push(&Unit) -> bool, bytes, finish -> (file, Made)}
mp4::finish(&mut file) -> Made                                                // also repairs; changes nothing on a finished clip
mp4::Film::{open(file), created, length, go_to(us), next_unit}
dav::Unpacker::{new(zone), push(&[u8]), end, next_unit}                       // from a connection
dav::Film::{open(file, zone), filmed, length, go_to(us), next_unit}           // on a disk

camera::Camera::{new(Setup), serve(io, from), misbehave(&[Fault]), set_clock_off, resize, clock, newest, asked, viewers, wrong_tries, heard, judge, still, film_file}
```

* `body` of a picture: its units with a length of four bytes (big endian) before
  each, without parameter sets, delimiters and filling (only a set that changes
  between two whole pictures stands in the picture it came with, for the decoder
  needs it there); of a JPEG the whole file. Sound: A-law or µ-law bytes, AAC access units, Opus packets, or samples
  of 16 bits, little endian (`pcm-s16`; G.726 and L16 become this).
* `description` comes with the first unit of a track and whenever it changes;
  `epoch` counts. `record` is what a decoder gets, `own_record` what the camera
  sent: a clip keeps the second.
* `next()` gives `None` at the end of a film. The session is then still there,
  and `play` can go elsewhere, for as long as the recorder keeps the place:
  behind the end no signs of life are sent, so after its time (60 s where it
  names none) `play` can say *Closed*, and the stream is opened again.
* After an `Err` the session is over. **Nothing is tried twice by itself**: a
  password that was refused is sent once, whatever the camera answers.
* `behind` is how far arrival fell behind the stream's own clock since the
  connection began; `None` while a recording plays.
* `gap_before`: packets missing before this picture, 0 where the number is not
  known. Nothing that leans on a missing picture is given out.

## Limits

Each is a constant beside the code it guards, and the test camera can break each
of those a stream can break.

| What | Most | Then |
|---|---|---|
| head of an answer · its lines | 16 KiB · 100 | the connection ends with a sentence that says so |
| an address | 2 KiB | the stream is not offered, and the sentence says so |
| a description (SDP) · tracks · formats of a track | 64 KiB · 16 · 16 | the first ends it; the others are left out |
| a unit | 8 MiB | the picture is dropped, and the next whole one awaited |
| a picture | 64,000,000 points, 16,888 on a side | *TooLarge*, before any byte of it is handed on |
| bytes that are no RTSP, in a row | 1,000,000 | *Garbled*; the connection ends |
| a parameter set · picture sets | 4 KiB · 64 | passed over |
| a document of metadata | 1 MiB | passed over |
| units that come while an answer is awaited, 256 bytes counted for each beside its own | 16 MiB | the rest is left out and counts as missing |
| what waits to be written to a camera that takes nothing | 64 KiB | what is said into it, reports and signs of life are left out |
| what a clip holds before it is written: pictures · sound while no picture comes | 16 MiB · 16 MiB and the longest gap | a piece is written · the sound is left out |
| pictures and units of sound in a clip of ours | 9,000,000 | the next whole picture begins another |
| beginnings of `.dav` frames that are none | 10,000 | the file is *too badly damaged* |
| whole pictures of a `.dav` file whose place is remembered | 1,000,000 | every second one is forgotten, and a jump lands a little earlier |
| a film file · its index · pictures and units in it | 8 GB · 256 MiB · 10,000,000 | said, and nothing of it is read |
| bytes of a film read without one picture or sound that can be given out | as many as the file has | the film is *too badly damaged*: an index can name the same bytes over and over |

| Waits | For |
|---|---|
| an answer | 10 s; 30 s behind a film that is still coming |
| anything at all while playing | 15 s, then *Silent* |
| the first whole picture | 60 s, then *NotOffered* with the reason |
| a sign of life | at half the time the camera names (60 s where it names none) |
| goodbye | 1 s |

## What goes over the wire: RTSP

*std*: RFC 2326 (1.0, what cameras speak), RFC 7826 (2.0) for what 1.0 leaves
open, RFC 3550 (RTP), RFC 4566 (SDP), RFC 6184 (H.264), RFC 7798 (H.265), RFC
2435 (JPEG), RFC 3640 and RFC 3016 (AAC), RFC 3551 (G.711, G.726, L16), RFC
7587 (Opus); the ONVIF Streaming Specification (replay, speaking back, JPEG
above 2040 points).

* **Everything inside the one connection** (`RTP/AVP/TCP;unicast;interleaved`):
  it goes through firewalls and jump hosts, and a loss is the camera's own. UDP
  is not spoken. A camera that answers `SETUP` with ports and sends inside the
  connection all the same is understood; one that really sends beside it is told
  apart by silence, and the sentence says so.
* The order is `OPTIONS` (only to learn the verbs), `DESCRIBE`, a `SETUP` for
  each track that is wanted, `PLAY`. Verbs are a closed list: `OPTIONS,
  DESCRIBE, SETUP, PLAY, PAUSE, GET_PARAMETER, TEARDOWN`.
* **Answers go to questions by `CSeq`.** One with another number is passed over:
  some cameras answer twice. A line without sense between two messages is
  skipped and counted.
* **A device names addresses; it does not choose whom we talk to.** From
  `Content-Base`, `Content-Location` and `a=control` only the path and the query
  are taken, for the connection that stands. A redirect (3xx) to the same place
  is followed once; one to another host is `Elsewhere`, and the login does not
  go along.
* **What a camera says in its own words** is cut, cleaned of control signs and
  of signs that turn the direction of writing, and left out where it repeats the
  address it was asked by.
* **Staying**: the verb of the device's file, then the other one where the first
  is refused. Receiver reports every 5 s count as well for many. Where it is the
  password that is refused, because somebody changed it meanwhile, no more signs
  of life are sent, in neither form: the camera counts, and locks.
* **A jump that is refused** leaves nothing playing, and what still comes of the
  film before is not taken for what is asked for next. What is live after a film
  goes on from the film's last time on, so `stream_us` never goes back.
* **Time.** RTP counts are made longer than 32 bits. Where a count jumps (back,
  or forward over 10 s; back over 2 s in a stream whose pictures are out of
  order) the stream's own time goes on by what passed here. `filmed` comes from
  the replay extension, else from sender reports, of which three must agree to
  half a second: cameras send wrong first ones. In a replay the reports hold
  zeros and are not read.
* **A lost packet** drops its picture and everything until the next whole one.
  One that says so itself (IDR, CRA, BLA) is whole, and in H.264 also a
  picture of nothing but I slices with a recovery point of 0 before it: some
  cameras send no other. The B pictures right behind such a one are shown before
  it and lean on the group that was lost, so they are left out with it.

## The parameter set that makes a decoder wait

*measured.* H.264 may send pictures in another order than they are shown. A
stream that does not say how far that goes obliges a careful decoder to keep
back as many pictures as its level allows: `min(16, floor(MaxDpbMbs(level) /
blocks))`, with MaxDpbMbs 8,100 for level 3.0, 18,000 for 3.1, 32,768 for 4.0
and 4.1, 34,816 for 4.2, 110,400 for 5.0, 184,320 for 5.1. A 704×480 light
stream was held back six pictures, 400 ms at 15 a second.

**The rule**: when an H.264 stream does not say `max_num_reorder_frames`,
whatever its order type, and no B slice (type 1 or 6) was seen, `record` holds
another SPS: everything up to the end of the VUI bit for bit, then
`bitstream_restriction_flag` 1, `motion_vectors_over_pic_boundaries_flag` 1,
`max_bytes_per_pic_denom` 2, `max_bits_per_mb_denom` 1, both
`log2_max_mv_length` 16, `max_num_reorder_frames` 0, `max_dec_frame_buffering` =
max(1, `max_num_ref_frames`). Without a VUI: VUI flag 1, eight zero bits, then
the same. If a B slice comes later, the camera's own set goes out with a new
description, marked *reordered*. **H.265 is left as it is**: it always says how
much it reorders. Test vectors, the first as a real light stream has it:

```
in   6764001eac2c6a82c0f69b828082a0000003002000000303d08000
out  6764001eac2c6a82c0f69b828082a0000003002000000303d1b41108d4
in   674d001ee5405017fca8                                        (no VUI at all)
out  674d001ee5405017fcb00da08846a0
```

## Names and records

* `avc1.` and bytes 1 to 3 of the SPS in hex: `avc1.64001E`. `hvc1.` profile `.`
  compatibility flags with their bits reversed, in hex, `.` `L` or `H` and the
  level `.` the constraint bytes in hex without trailing zeros:
  `hvc1.1.6.L90.B0`. Always `hvc1`, never `hev1`: some players refuse it.
* `avcC` (ISO/IEC 14496-15, 5.3.3): 1, profile, compatibility, level, 0xFF,
  0xE1, length and SPS, 1, length and PPS; for the profiles 100, 110, 122, 144
  also 0xFC | chroma format, 0xF8 | (depth − 8) twice, 0.
* `hvcC` (8.3.3): 1, the 12 bytes of the general profile, tier, constraints and
  level (bytes 3 to 14 of the SPS without emulation bytes), 0xF0 0x00, 0xFC,
  0xFC | chroma format, 0xF8 | (depth − 8) for brightness and for colour, 0 0,
  (sub-layers << 3) | 4 | 3, 3, then for 32, 33, 34: 0x80 | type, 0 1, length
  and unit.

## The film file

*std*: ISO/IEC 14496-12, -14, -15; *measured* with ffmpeg. A plain MP4 written
in pieces, so that a power cut leaves a good file, and finished into one index.
`[ ]` is a full box with version and flags; big endian.

```
ftyp  'isom' 0x200  'isom' 'iso2' 'iso5' 'iso6' 'mp41'
free  8 zero bytes                                      16 bytes in all: becomes the head of one large mdat when finished
moov  [mvhd 0,0]  created, changed (seconds since 1904, UTC), timescale 1000, duration 0, …
      trak  [tkhd 0,3] …  mdia  [mdhd 0,0] timescale (picture 90000, sound its rate) …  stbl  [stsd 0,0] 1, sample entry, the other tables empty
      mvex  [trex 0,0]  track, 1, default duration, default size, 0        (picture 0,0; 16-bit sound 1, 2 × channels)
── at every whole picture, and once a second where none comes:
moof  [mfhd 0,0] number from 1
      traf  [tfhd 0,0x020000] track   [tfdt 1,0] time of the first sample (64 bit)
            [trun 0,0x000701] count, offset, then per picture: duration, size, flags (key 0x02000000, other 0x01010000)
            [trun 1,0x000f01] the same and how much later it is shown      (only where pictures are out of order)
      traf  … [trun 0,0x000001] count, offset          (16-bit sound: all samples alike)
mdat  the pictures, then the sound
```

* `offset` counts from the start of the `moof`. Sample entries: `avc1`, `hvc1`;
  a JPEG stream is `mp4v` with an `esds` of object type 0x6C, which ffmpeg
  reads and no browser shows (above); QuickTime's own `jpeg` entry would not make
  a standard MP4. AAC goes
  in as it comes (`mp4a`); every other sound becomes samples of 16 bits, `sowt`,
  which plays everywhere we tried, where `ipcm` was silent in one engine. Opus
  cannot be kept (*NotKept*): a clip without it is made.
* **Finishing**: a second `moov` at the end, without `mvex`, with durations and
  full tables (`stts`, `ctts` where needed, `stss`, `stsc`, `stsz`, `co64`; an
  `elst` where a track begins later than the film); sync. Then `free` is
  written over with `00 00 00 01 'mdat'` and, in 64 bits, the length up to the
  second `moov`; sync. A power cut between any two writes leaves a good film
  (tested at every write).
* **Repair** is the same function: a last piece that is not whole goes, and one
  whose bytes are zeros, because a disk without power can keep a file's length
  and not its content. Written bytes are brought to the disk every 5 s of film.
* **Time** comes from the stream's clock, `created` from ours. In a hole the
  last picture stands until the next, and sound is silent: nothing is invented.
  Over 30 s (`Start.longest_gap`), or when coding or size change, the clip says
  *another one*, and the same unit begins the next. For units of a recording
  the moments of filming count as well, because a recorder leaves its holes out.
* A clip that never had a picture is *Empty*, and whoever made the file removes
  it. One whose head was spoilt is left as it is.
* Reading others' films: `avc1`, `avc3`, `hvc1`, `hev1`, `mp4v` with 0x6C,
  `jpeg`, `mjpa`, `mp4a`, `sowt`, `twos`, `alaw`, `ulaw`; one index or pieces;
  edit lists that only move a track. The rest is named in the refusal. A JPEG
  whose head cannot be read is left out, whatever size the track claims, and the
  next says that something is missing. A file that breaks off says so where it
  does.

## `.dav`

*project*: the layout FFmpeg's `dhav` reader and others found; facts, not their
code. *measured* with files of our own, which ffprobe and we read alike. Little
endian. After rubbish, the next `DHAV`; some files begin with `DAHUA` and 1,024
bytes of head.

| At | Size | Field |
|---|---|---|
| 0 | 4 | `DHAV` |
| 4 | u8 | 0xFD key picture, 0xFC other picture, 0xF0 sound, 0xF1 information (its head is 20 bytes; skipped by its length) |
| 5, 6, 7 | u8 | sub-kind, channel, sub-number |
| 8 · 12 | u32 | number of the frame · length of the whole frame with its tail |
| 16 | u32 | date: seconds 6 bits, minutes 6, hours 5, day 5, month 4, year − 2000 6: **the device's local time** |
| 20 | u16 | a running count of milliseconds that runs over |
| 22 · 23 | u8 | length of the extension · sum of the 23 bytes before, which is not checked |
| 24 | … | extension, then units with start codes, or sound |
| end | 8 | `dhav`, length again |

Extension: 0x81 (4 bytes: –, codec, pictures a second; codec 2, 4, 8 H.264, 0x0C
H.265, 3 JPEG); 0x82 (8: –, –, –, width u16, height u16); 0x80 (4: –, width/8,
height/8); 0x83 (4: channels, codec, index of the rate; 0x0E A-law, 0x0A and
0x16 µ-law, 0x1A AAC, 0x0C and 0x10 16-bit), 0x8C the same in 8 bytes; 0x88,
0x91 to 0x93, 0x95, 0x9A, 0x9B, 0xB3 are 8 bytes long, 0x84, 0x85, 0x8B, 0x94,
0x96, 0xA0, 0xB2, 0xB4 are 4; anything else: skip the rest. Rates by index:
8000, 4000, 8000, 11025, 16000, 20000, 22050, 32000, 44100, 48000, 96000,
192000, 64000.

* **A frame counts when its tail says the same length.** A head whose tail is
  not there hides nothing behind it: the next `DHAV` inside it is tried.
* **Time**: the differences of the count place the pictures, and the dates say
  how often it ran over and where the whole lies; each frame narrows the
  moment, which is known to a second at first and to a fraction after the first
  change of a second. Where count and date do not fit (over 1.5 s), the date
  alone counts; but where the date goes back by up to 10 s, somebody put the
  clock right, and the count alone places the pictures. In some files the count
  stands still: from the fourth picture at one count the dates say when a second
  begins, and the pictures a second where in it each lies.
* **The zone is asked of the caller**: the file holds local time and does not
  say which. `filmed` is UTC with that zone taken off.
* A hole over 10 s is not waited through; the picture behind it says
  `gap_before` and its own moment. So a file with a hole becomes two clips.
* AAC lies in frames with their own heads (ADTS). *assumed*: no file was seen.
* **Encrypted recordings exist.** When 26 pictures in a row hold nothing that
  can be one, the film is said to be unreadable and most likely encrypted: a
  guess, and worded as one. Nothing is tried on it.

## Film from a recorder that follows the standard

*std* (ONVIF Streaming Specification, "Playback"). `Require: onvif-replay` in
`SETUP` and `PLAY` (551: not offered). `Range: clock=20261225T093000.000Z-` in
UTC; the stream begins at the whole picture at or before that moment, in a gap
at the next stretch. `Rate-Control: no`: as fast as the wire carries it.
`Scale: -1.0` backwards: groups come newest first, pictures inside a group
forwards. `Frames: intra` or `intra/4000`. `Immediate: yes`: jump and drop what
is under way. The first packet of a picture carries the extension **0xABAC**,
length 3: 64 bits NTP time, then the bits C (key), E (end of a stretch), D (a
gap lies before), T (nothing more), then the low byte of the `PLAY`'s `CSeq`, by
which pictures of an older question are told from those of the new one (for 30 s
after a jump; a recorder that writes the old number longer does not count on).
Where that byte would be the same again, after 255 other requests, two numbers
are left out.
Answers
can wait behind film nobody read: while waiting for one, what comes is kept, up
to 16 MiB.

Recorders that play over addresses of their own are asked for the address, and
what comes is a stream like any other.

## Speaking back

*std* (ONVIF Streaming Specification, "Back channel"). `Require:
www.onvif.org/ver20/backchannel` in `DESCRIBE`, `SETUP`, `PLAY`, `TEARDOWN`;
`551` is *not offered*. The answer holds one more sound section with
`a=sendonly`, written from our side. (A camera that writes the word at its
pictures means itself, and then it says nothing of its sound either.) One of its formats is taken (G.711
or L16, 8 kHz, one channel), and nothing is sent before the 200 to `PLAY`. Packets of 20 ms,
160 bytes, marker on the first after a pause, our own source number, real pace;
silence is not sent. `say` takes samples of 16 bits at 8 kHz and holds at most a
second of them: what is later than that is not said any more.

## The camera

One small server over any pair of pipes: RTSP with everything above from the
other side, and every web request handed to a function (`Setup.web`), so that
the lab can make any device out of data. `Setup.streams` answers which address
is a stream, `Guard` how it signs people in and when it locks. Without `web` a
web request gets a 404. All its random numbers come from `Setup.seed`.

Its pictures are 16×16 blocks. The top row is 20 cells, bit k of the picture's
number white (235) or black (16); the second row holds one white block that
walks; below are grey steps with a little colour, the camera's name and the time
in block letters, and "LAB". Whoever reads the top row back knows which picture
it is, so a test can tell a live picture from an old one.

**What ships sends JPEG and nothing else.** With the feature `testing` it also
writes H.264 and H.265 that are legal and were not encoded: a whole picture of
raw blocks, then pictures of *nothing changed* blocks and raw ones where
something did change. No crate that ships may switch this on, until the owner
has decided what sending them takes in patent licences: a build for release with
this feature does not compile, and a test reads every manifest of the workspace
(`no_manifest_of_the_product_switches_the_other_writers_on`).

* **H.264** (fields in order; ue, se are Exp-Golomb). SPS: `66, 0xE0, level,
  ue0, ue0, ue2 (order type 2), ue1 (one reference), 0, ue(w−1), ue(h−1), 1, 1,
  cropping, VUI: 1, 0,0,0,0, timing 1, 1:32, 2·fps:32, 1, 0,0,0, restriction 1:
  1, ue0, ue0, ue16, ue16, ue0, ue1`. PPS: `ue0, ue0, 0, 0, ue0, ue0, ue0, 0,
  00, se0, se0, se0, 1, 0, 0`. Slice: `ue0, ue7 (key) | ue5, ue0, frame number 4
  bits, [key: ue(group mod 2), 0, 0 | other: 0, 0, 0], se0, ue1`. Blocks of a
  key picture: `ue25`, zero bits to the byte, 256 + 64 + 64 bytes; of others:
  `ue(run of unchanged blocks)`, `ue30`, zero bits, 384 bytes, a last run if
  any. Unit heads 0x67, 0x68, 0x65, 0x41.
* **H.265**: tree block = smallest coding block = 16, so no split is coded;
  `pcm_enabled`, 8 bits, size 16 only, not loop filtered; one reference, no
  temporal vectors, one merge candidate, deblocking off in the PPS, qp 26. For
  each block, in the arithmetic coder of 9.3.4: in other pictures `cu_skip_flag`
  (contexts by left and upper neighbour, start values 197, 185, 201), 1 for
  unchanged and nothing else, else `pred_mode_flag` 1 (149); then `part_mode` 1
  (start 184 in key pictures, 154 in others), `pcm_flag` 1 by the terminating
  bin, flush, zero bits to the byte, 384 raw bytes, the coder started anew,
  contexts kept; after every block `end_of_slice_segment_flag`. Unit heads 0x40
  01, 0x42 01, 0x44 01, 0x26 01, 0x02 01.

It misbehaves on command (`Fault`): refuses everybody, is full, falls silent,
closes in the middle of a picture, writes lines of its software between its
messages, answers twice, uses a nonce once, refuses signs of life, loses every
so-manieth packet, begins in the middle of a group, sends no or few whole
pictures, sends the moving grey of a recorder without its camera, repeats the
request in its answers, names ports, sends beside the connection, sends its
viewers elsewhere, and breaks every limit above. A viewer that says nothing for
60 s is taken for gone.

## Tests

* By their names in `src/**/*tests.rs` (`cargo test -p nocturne-video`); time
  is `tokio`'s, paused, so a minute of stream costs milliseconds.
* **Other programs' bytes**: `tests/streams` (packets) and `tests/films`, both
  made with ffmpeg 6.1.1 from its own test picture.
* **Judges** (`src/judges.rs`): where ffmpeg and ffprobe are installed they read
  our streams, our clips and our `.dav` files and must show picture for picture
  what was painted, and watch the camera over a connection of this computer to
  itself. Else these tests skip with that reason. `tests/judged` holds what was
  judged once, with SHA-256 in the test, so that a writer cannot change unseen
  where no judge is installed. To change a writer on purpose:
  `cargo test -p nocturne-video --lib -- --ignored the_judged_files`, then the
  judges, then the sums.
* **Strangers** (`src/fuzz.rs`): every reader is given good bytes with a few
  changed, left out, doubled and moved, from a fixed seed.
  `NOCTURNE_FUZZ=<number>` takes another one, for a loop that runs for an hour.

## Not here

UDP and multicast; SRTP; RTSP over HTTP; H.266, AV1, VP8 and MPEG-4 pictures (a
track of these is *Unreadable* with its name); G.723 and G.729 sound; decoding
of any kind; writing Opus into a clip; finding out what a maker calls a stream
(the device's file says it).
