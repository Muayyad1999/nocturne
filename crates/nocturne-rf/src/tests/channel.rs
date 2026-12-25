//! Which rows of a device's own list a channel spans (T12), which survey bins
//! it lies on, and what is no channel.

use crate::{Channel, ListRow, Radar, Span, rows_spanned};

/// A row of a device's list as the drivers would hand it over.
fn row(control_mhz: u32, radar: Option<bool>, max_power_dbm: Option<i32>) -> ListRow {
    ListRow {
        control_mhz,
        widths: vec![20, 40, 80],
        radar,
        max_power_dbm,
        restrictions: Vec::new(),
    }
}

fn controls(rows: &[&ListRow]) -> Vec<u32> {
    rows.iter().map(|row| row.control_mhz).collect()
}

#[test]
fn a_channel_its_control_channel_does_not_sit_in_is_none() {
    // The furthest its centre may lie from the control frequency, by width:
    // what is narrower than a control channel sits in it.
    let furthest = [
        (5, 7),
        (10, 5),
        (20, 0),
        (30, 5),
        (40, 10),
        (80, 30),
        (160, 70),
        (320, 150),
        // Four channels of 2.16 GHz: the widest any standard defines.
        (8_640, 4310),
    ];
    for (width, furthest) in furthest {
        for offset in [-furthest, 0, furthest] {
            let channel = Channel::new(5745, width, offset);
            assert_eq!(channel.fault(), None, "{channel:?}");
        }
        for offset in [i32::MIN, -furthest - 1, furthest + 1, i32::MAX] {
            let beside = Channel::new(5745, width, offset);
            assert!(beside.fault().is_some(), "{beside:?}");
        }
    }
    assert_eq!(
        Channel::new(5745, 40, 200).fault().unwrap(),
        "5745 MHz is no control channel of 5925-5965 MHz"
    );
    for width in [0, 8_641, u32::MAX] {
        let none = Channel::new(5745, width, 0);
        assert_eq!(none.fault().unwrap(), format!("{width} MHz wide"));
    }
}

#[test]
fn a_span_lies_on_every_bin_it_shares_spectrum_with_and_on_no_other() {
    let bins = |lo_khz: i64, hi_khz: i64| Span { lo_khz, hi_khz }.bins();
    assert_eq!(bins(5_735_000, 5_755_000), [5735, 5740, 5745, 5750]);
    // Off the grid by half a bin, or by a kilohertz at either edge.
    assert_eq!(bins(5_742_500, 5_747_500), [5740, 5745]);
    assert_eq!(bins(5_744_999, 5_750_001), [5740, 5745, 5750]);
    // There is no spectrum under 0, and none a radio uses from 200 GHz on.
    assert_eq!(bins(-10_000, 7_000), [0, 5]);
    assert_eq!(bins(199_990_000, 200_030_000), [199_990, 199_995]);

    // A stretch of nothing, or one that ends before it begins, lies on no bin
    // and shares nothing with what is around it.
    let around = Channel::new(5745, 20, 0).span();
    for (lo_khz, hi_khz) in [(5_747_000, 5_747_000), (5_750_000, 5_740_000)] {
        let nothing = Span { lo_khz, hi_khz };
        assert!(nothing.is_empty());
        assert_eq!(nothing.bins(), Vec::<u32>::new());
        assert!(!nothing.overlaps(&around) && !around.overlaps(&nothing));
    }
}

#[test]
fn a_span_is_written_with_the_decimals_it_needs() {
    let written = |lo_khz, hi_khz| Span { lo_khz, hi_khz }.to_string();
    assert_eq!(written(5_735_000, 5_755_000), "5735-5755 MHz");
    assert_eq!(written(5_742_500, 5_747_125), "5742.5-5747.125 MHz");
    assert_eq!(written(0, 10_000), "0-10 MHz");
    assert_eq!(written(-10_000, 10_000), "-10-10 MHz");
}

#[test]
fn a_span_that_ends_on_a_row_does_not_include_it() {
    // T12 (e): 5640 is clear, 5660 is a radar row.
    let rows = [
        row(5620, Some(false), Some(30)),
        row(5640, Some(false), Some(30)),
        row(5660, Some(true), Some(30)),
        row(5680, Some(false), Some(30)),
        row(5700, Some(false), Some(30)),
    ];

    // 5640/20 ends at 5650, where the row at 5660 begins.
    let ends_at_5650 = Channel::new(5640, 20, 0);
    assert_eq!(
        ends_at_5650.span(),
        Span {
            lo_khz: 5_630_000,
            hi_khz: 5_650_000
        }
    );
    let spanned = rows_spanned(&ends_at_5650, &rows);
    assert_eq!(controls(&spanned.rows), vec![5640]);
    assert_eq!(spanned.radar(), Radar::NotRadar);

    // A 40 MHz channel ending there too: control 5620, centre 5630.
    let wide = rows_spanned(&Channel::new(5620, 40, 10), &rows);
    assert_eq!(controls(&wide.rows), vec![5620, 5640]);
    assert_eq!(wide.radar(), Radar::NotRadar);

    // The same at the other edge: 5680/20 begins at 5670, where 5660 ends.
    let begins_at_5670 = rows_spanned(&Channel::new(5680, 20, 0), &rows);
    assert_eq!(controls(&begins_at_5670.rows), vec![5680]);
    assert_eq!(begins_at_5670.radar(), Radar::NotRadar);

    // One megahertz further and the channel lies on the radar row.
    let one_more = rows_spanned(&Channel::new(5641, 20, 0), &rows);
    assert_eq!(controls(&one_more.rows), vec![5640, 5660]);
    assert_eq!(one_more.radar(), Radar::Radar);
}

#[test]
fn a_radar_row_anywhere_under_the_span_refuses_the_channel() {
    // A block of 20 MHz rows, 5500 to 5580, all clear but 5540.
    let rows = [
        row(5500, Some(false), Some(30)),
        row(5520, Some(false), Some(30)),
        row(5540, Some(true), Some(30)),
        row(5560, Some(false), Some(30)),
        row(5580, Some(false), Some(30)),
    ];

    // The control row alone is clear...
    let control_only = rows_spanned(&Channel::new(5500, 20, 0), &rows);
    assert_eq!(control_only.radar(), Radar::NotRadar);
    // ...and the 80 MHz channel on it (5530/80) spans the radar row as its
    // third piece.
    let eighty = rows_spanned(&Channel::new(5500, 80, 30), &rows);
    assert_eq!(controls(&eighty.rows), vec![5500, 5520, 5540, 5560]);
    assert_eq!(eighty.radar(), Radar::Radar);
    // A channel off the 20 MHz grid lies on half of it, and that is enough.
    let off_grid = rows_spanned(&Channel::new(5530, 20, 0), &rows);
    assert_eq!(controls(&off_grid.rows), vec![5520, 5540]);
    assert_eq!(off_grid.radar(), Radar::Radar);

    // T12 (a): every row under the span marked clear: not a radar channel,
    // and the permitted power is the lowest figure among those rows.
    let clear = [
        row(5500, Some(false), Some(30)),
        row(5520, Some(false), Some(27)),
        row(5540, Some(false), Some(30)),
        row(5560, Some(false), Some(30)),
    ];
    let clear_eighty = rows_spanned(&Channel::new(5500, 80, 30), &clear);
    assert_eq!(clear_eighty.radar(), Radar::NotRadar);
    assert_eq!(clear_eighty.power_dbm(), Some(27));
    assert!(clear_eighty.fully_listed());

    // T12 (c): one row under the span with no mark is unknown, never clear.
    let unmarked = [
        row(5500, Some(false), Some(30)),
        row(5520, Some(false), Some(30)),
        row(5540, None, Some(30)),
        row(5560, Some(false), Some(30)),
    ];
    assert_eq!(
        rows_spanned(&Channel::new(5500, 80, 30), &unmarked).radar(),
        Radar::Unknown
    );

    // T12 (d): a row under the span with no power figure leaves the
    // permitted power unknown.
    let no_figure = [
        row(5500, Some(false), Some(30)),
        row(5520, Some(false), None),
    ];
    let forty = rows_spanned(&Channel::new(5500, 40, 10), &no_figure);
    assert_eq!(forty.radar(), Radar::NotRadar);
    assert_eq!(forty.power_dbm(), None);

    // Spectrum the list does not hold at all is not clear either: the top
    // of a block, whose other half lies on no row.
    let top_of_block = rows_spanned(&Channel::new(5580, 40, 10), &rows);
    assert_eq!(controls(&top_of_block.rows), vec![5580]);
    assert_eq!(
        top_of_block.unlisted,
        vec![Span {
            lo_khz: 5_590_000,
            hi_khz: 5_610_000
        }]
    );
    assert_eq!(top_of_block.radar(), Radar::Unknown);
    assert_eq!(top_of_block.power_dbm(), None);
    // Nor is a hole in it, from the row before it to the row after.
    let with_a_hole = [rows[0].clone(), rows[3].clone()];
    let holed = rows_spanned(&Channel::new(5500, 80, 30), &with_a_hole);
    assert_eq!(controls(&holed.rows), vec![5500, 5560]);
    assert_eq!(
        holed.unlisted,
        vec![Span {
            lo_khz: 5_510_000,
            hi_khz: 5_550_000
        }]
    );
    assert_eq!(holed.radar(), Radar::Unknown);
    // And a list that could not be read is no list.
    assert_eq!(
        rows_spanned(&Channel::new(5500, 20, 0), &[]).radar(),
        Radar::Unknown
    );
}

#[test]
fn a_list_in_any_order_or_with_a_row_given_twice_reads_the_same() {
    // The four rows under 5530/80, listed out of order: together they still
    // cover the whole span.
    let rows = [
        row(5540, Some(false), Some(30)),
        row(5500, Some(false), Some(30)),
        row(5560, Some(false), Some(30)),
        row(5520, Some(false), Some(27)),
    ];
    let eighty = Channel::new(5500, 80, 30);
    let shuffled = rows_spanned(&eighty, &rows);
    assert_eq!(controls(&shuffled.rows), vec![5540, 5500, 5560, 5520]);
    assert!(shuffled.unlisted.is_empty());
    assert_eq!(shuffled.radar(), Radar::NotRadar);
    assert_eq!(shuffled.power_dbm(), Some(27));

    // A row given twice that disagrees with itself counts at its worst: a
    // radar mark on either, a power figure missing from either, the lower
    // figure of the two.
    let with = |extra: ListRow| {
        let mut list = rows.to_vec();
        list.push(extra);
        rows_spanned(&eighty, &list).radar()
    };
    assert_eq!(with(row(5520, Some(true), Some(30))), Radar::Radar);
    assert_eq!(with(row(5520, None, Some(30))), Radar::Unknown);
    let power = |extra: ListRow| {
        let mut list = rows.to_vec();
        list.push(extra);
        rows_spanned(&eighty, &list).power_dbm()
    };
    assert_eq!(power(row(5540, Some(false), None)), None);
    assert_eq!(power(row(5540, Some(false), Some(20))), Some(20));
}

#[test]
fn spectrum_no_row_holds_is_never_clear_in_any_band() {
    // 2.4 GHz: rows 5 MHz apart, each a 20 MHz channel, so 2437/20 lies on
    // the seven rows from 2422 to 2452, and the lowest figure among them is
    // its permitted power.
    let band = (2412..=2472)
        .step_by(5)
        .map(|control| {
            row(
                control,
                Some(false),
                Some(if control == 2452 { 17 } else { 20 }),
            )
        })
        .collect::<Vec<_>>();
    let six = rows_spanned(&Channel::new(2437, 20, 0), &band);
    assert_eq!(
        controls(&six.rows),
        vec![2422, 2427, 2432, 2437, 2442, 2447, 2452]
    );
    assert_eq!(six.radar(), Radar::NotRadar);
    assert_eq!(six.power_dbm(), Some(17));
    // The very top of the band: a 40 MHz channel above channel 13 lies half
    // on spectrum the list does not hold.
    let thirteen = rows_spanned(&Channel::new(2472, 40, 10), &band);
    assert_eq!(
        thirteen.unlisted,
        vec![Span {
            lo_khz: 2_482_000,
            hi_khz: 2_502_000
        }]
    );
    assert_eq!(thirteen.radar(), Radar::Unknown);
    assert_eq!(thirteen.power_dbm(), None);

    // 5 GHz with the radar rows 5260 to 5320 left out of the list (a
    // country that does not permit them): 5250/160 spans the gap they leave,
    // and spectrum no row holds is unknown, not clear.
    let unii1 = [5180, 5200, 5220, 5240].map(|control| row(control, Some(false), Some(23)));
    let across = rows_spanned(&Channel::new(5180, 160, 70), &unii1);
    assert_eq!(controls(&across.rows), vec![5180, 5200, 5220, 5240]);
    assert_eq!(
        across.unlisted,
        vec![Span {
            lo_khz: 5_250_000,
            hi_khz: 5_330_000
        }]
    );
    assert_eq!(across.radar(), Radar::Unknown);
    assert_eq!(across.power_dbm(), None);
    assert!(!across.fully_listed());
    // With those rows listed, and marked radar as they are, it is a radar
    // channel.
    let mut unii2 = unii1.to_vec();
    unii2.extend([5260, 5280, 5300, 5320].map(|control| row(control, Some(true), Some(23))));
    assert_eq!(
        rows_spanned(&Channel::new(5180, 160, 70), &unii2).radar(),
        Radar::Radar
    );
}
