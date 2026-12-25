//! The tables the lab radio's air is worked out from.
//!
//! They are the simulator's own copy of the radio engine's default tables
//! (`nocturne-rf`), written down here and not linked: a rate a lab achieves
//! must come from something that is not the engine that predicts it, or a lab
//! could do nothing but agree. The copy is public so that the lab crate, which
//! may depend on both, can pin the two equal in a test
//! (`docs/dev/spec-radio.md`, *The simulator's air is its own*).
//!
//! Levels are in whole hundredths of a decibel: no logarithm is computed, and
//! every platform gets the same.

/// The quiet level of a channel, by its width in MHz, in hundredths of a dBm:
/// -101 dBm in every 5 MHz bin (`quiet_bin`), summed over the bins the width
/// has.
pub const QUIET_CDBM: [(u32, i64); 3] = [(20, -9498), (40, -9197), (80, -8896)];

/// The signal-to-noise each modulation needs, in dB, lowest modulation first
/// (`snr_req`).
pub const SNR_REQ_DB: [i64; 10] = [4, 7, 9, 12, 16, 20, 21, 22, 27, 29];

/// The data bits each modulation carries per subcarrier and stream, in sixths
/// of a bit (`bits`: 1/2, 1, 1 1/2, 2, 3, 4, 4 1/2, 5, 6 and 6 2/3).
pub const BITS_SIXTHS: [u64; 10] = [3, 6, 9, 12, 18, 24, 27, 30, 36, 40];

/// The data subcarriers of a channel, by its width in MHz (`nsd`).
pub const DATA_SUBCARRIERS: [(u32, u64); 3] = [(20, 52), (40, 108), (80, 234)];

/// The spatial streams a lab radio sends, and the length of its symbol in
/// microseconds (`tsym`).
pub const STREAMS: u64 = 2;
pub const SYMBOL_US: u64 = 4;

/// What is taken off a transmitter that lies only partly inside a receiver's
/// channel, in hundredths of a dB, by how many sixteenths of its own width are
/// inside: `10 log10(16 / n)` for `n` from 1 to 16.
pub const SHARE_CDB: [i64; 16] = [
    1204, 903, 727, 602, 505, 426, 359, 301, 250, 204, 163, 125, 90, 58, 28, 0,
];

/// What is taken off a transmitter that lies beside a receiver's channel and
/// not inside it: hundredths of a dB while the gap between the two, edge to edge,
/// is under that many MHz (`leak`). From the last gap on it is not heard.
pub const LEAK_CDB: [(u32, i64); 3] = [(10, 2000), (20, 2800), (40, 4000)];

/// The quiet level of a channel of this width. A lab radio has no other
/// widths than the table's; anything else is taken as 20 MHz.
pub(crate) fn quiet_cdbm(width_mhz: u32) -> i64 {
    by_width(&QUIET_CDBM, width_mhz)
}

fn by_width<T: Copy>(table: &[(u32, T); 3], width_mhz: u32) -> T {
    table
        .iter()
        .find(|(width, _)| *width == width_mhz)
        .unwrap_or(&table[0])
        .1
}

/// The highest modulation whose threshold a signal-to-noise meets, by its
/// place in [`SNR_REQ_DB`]; `None` below the lowest, where nothing can be
/// received.
pub fn modulation(snr_cdb: i64) -> Option<usize> {
    SNR_REQ_DB.iter().rposition(|need| snr_cdb >= need * 100)
}

/// The rate a signal-to-noise carries on a channel of this width, in tenths
/// of Mbit/s: `streams × subcarriers × bits / symbol` of the modulation it
/// meets, and 0 where it meets none.
pub fn rate_tenths(snr_cdb: i64, width_mhz: u32) -> u64 {
    let Some(bits) = modulation(snr_cdb).and_then(|index| BITS_SIXTHS.get(index)) else {
        return 0;
    };
    // Bits per microsecond are Mbit/s: tenths of them, out of sixths of a
    // bit, rounded to the nearest.
    let sixtieths = STREAMS * by_width(&DATA_SUBCARRIERS, width_mhz) * bits * 10;
    let per = 6 * SYMBOL_US;
    (sixtieths + per / 2) / per
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_follow_the_engines_default_table() {
        // The top of each width: 173.3, 360 and 780 Mbit/s with two streams.
        assert_eq!(rate_tenths(2900, 20), 1733);
        assert_eq!(rate_tenths(2900, 40), 3600);
        assert_eq!(rate_tenths(2900, 80), 7800);
        // A threshold met exactly is met; just under it is not.
        assert_eq!(rate_tenths(400, 20), 130);
        assert_eq!(rate_tenths(399, 20), 0);
        assert_eq!((modulation(400), modulation(399)), (Some(0), None));
        assert_eq!(modulation(i64::MAX), Some(9));
        // 15 dB is the fourth modulation, two bits: 2 × 108 × 2 / 4.
        assert_eq!(rate_tenths(1500, 40), 1080);
        // Every step at 20 MHz: where it begins, and what it carries.
        let steps = [
            (4, 130),
            (7, 260),
            (9, 390),
            (12, 520),
            (16, 780),
            (20, 1040),
            (21, 1170),
            (22, 1300),
            (27, 1560),
            (29, 1733),
        ];
        let mut below = 0;
        for (need, tenths) in steps {
            assert_eq!(rate_tenths(need * 100 - 1, 20), below, "under {need} dB");
            assert_eq!(rate_tenths(need * 100, 20), tenths, "{need} dB");
            below = tenths;
        }
    }

    /// The tables are written down so that no logarithm is computed where a
    /// lab runs. Here one may be.
    #[test]
    fn the_levels_written_down_are_the_logarithms_they_stand_for() {
        let cdb = |ratio: f64| (1000.0 * ratio.log10()).round() as i64;
        for (width, quiet) in QUIET_CDBM {
            assert_eq!(quiet, cdb(f64::from(width / 5)) - 10_100, "{width} MHz");
        }
        for (share, sixteenths) in SHARE_CDB.into_iter().zip(1..) {
            assert_eq!(share, cdb(16.0 / f64::from(sixteenths)), "{sixteenths}/16");
        }
    }

    #[test]
    fn the_tables_rise_together() {
        assert!(SNR_REQ_DB.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(BITS_SIXTHS.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(QUIET_CDBM.windows(2).all(|pair| pair[0].1 < pair[1].1));
        assert!(LEAK_CDB.windows(2).all(|pair| pair[0] < pair[1]));
        // More of a transmitter inside the channel is never heard as less,
        // and the least of it inside is still more than all of it beside.
        assert!(SHARE_CDB.windows(2).all(|pair| pair[0] > pair[1]));
        assert!(SHARE_CDB[0] < LEAK_CDB[0].1);
    }
}
