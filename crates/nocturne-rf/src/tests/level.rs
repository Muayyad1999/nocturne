//! `lin`, `db` and the comparison with a threshold.

use crate::{db, hundredths, lin, meets};

/// `lin`: the argument, the bits every machine must give, and the true
/// value rounded to the nearest double (from 80-digit decimal arithmetic),
/// which the bits are within one unit in the last place of.
const LIN: &[(f64, u64, f64)] = &[
    (0.0, 0x3ff0_0000_0000_0000, 1.0),
    (10.0, 0x4024_0000_0000_0000, 10.0),
    (20.0, 0x4059_0000_0000_0000, 100.0),
    (-10.0, 0x3fb9_9999_9999_999a, 0.1),
    (-20.0, 0x3f84_7ae1_47ae_147b, 0.01),
    (3.0, 0x3fff_ec98_2d5b_b8af, 1.995_262_314_968_879_5),
    (-3.0, 0x3fe0_09b9_cf33_4252, 0.501_187_233_627_272_2),
    (0.3, 0x3ff1_24f1_6d50_7359, 1.071_519_305_237_606_4),
    (0.5, 0x3ff1_f3c9_9f6b_c436, 1.122_018_454_301_963_3),
    (2.5, 0x3ffc_73d5_1c54_470d, 1.778_279_410_038_922_8),
    (6.020_599_913_279_624, 0x4010_0000_0000_0000, 4.0),
    (-101.0, 0x3dd5_d596_8969_7957, 7.943_282_347_242_815e-11),
    (-174.0, 0x3c52_5c05_17f8_c41e, 3.981_071_705_534_973e-18),
    (-55.0, 0x3eca_86f0_875f_cf95, 3.162_277_660_168_379e-6),
    (-64.0, 0x3e9a_b76d_da3d_5404, 3.981_071_705_534_972_4e-7),
    (
        -76.020_599_913_279_63,
        0x3e5a_d7f2_9abc_af47,
        2.499_999_999_999_999_2e-8,
    ),
    (23.0, 0x4068_f0d6_e36f_a849, 199.526_231_496_887_96),
    (30.0, 0x408f_4000_0000_0000, 1000.0),
    (27.5, 0x4081_92bb_08b3_8ecd, 562.341_325_190_349),
    (-95.5, 0x3df3_5e26_d4f7_9841, 2.818_382_931_264_453_6e-10),
    (-1e-9, 0x3fef_ffff_ffe0_5a80, 0.999_999_999_769_741_5),
    (1e-9, 0x3ff0_0000_000f_d2c0, 1.000_000_000_230_258_5),
    (300.0, 0x4629_3e59_39a0_8cea, 1e30),
    (-300.0, 0x39b4_484b_feeb_c2a0, 1e-30),
    // Two whose last bit rests on the last term of the series.
    (0.898_927, 0x3ff3_adef_9f20_2d41, 1.229_964_849_076_012_4),
    (0.920_23, 0x3ff3_c6b5_73d3_3127, 1.236_012_890_282_902),
];

/// `db`, the same way.
const DB: &[(f64, u64, f64)] = &[
    (1.0, 0x0000_0000_0000_0000, 0.0),
    (10.0, 0x4024_0000_0000_0000, 10.0),
    (100.0, 0x4034_0000_0000_0000, 20.0),
    (1e6, 0x404e_0000_0000_0000, 60.0),
    (0.1, 0xc024_0000_0000_0000, -10.0),
    (0.01, 0xc034_0000_0000_0000, -20.0),
    (1e-10, 0xc059_0000_0000_0000, -100.0),
    (2.0, 0x4008_1518_24c7_5880, 3.010_299_956_639_812),
    (4.0, 0x4018_1518_24c7_587f, 6.020_599_913_279_624),
    (5.0, 0x401b_f573_ed9c_53c1, 6.989_700_043_360_188),
    (8.0, 0x4022_0fd2_1b95_825f, 9.030_899_869_919_436),
    (3.0, 0x4013_15b8_bdf1_e5be, 4.771_212_547_196_624),
    (0.5, 0xc008_1518_24c7_587f, -3.010_299_956_639_812),
    (5e6, 0x4050_bf57_3ed9_c53c, 66.989_700_043_360_19),
    (1.5, 0x3ffc_2cb2_ae38_e5fa, 1.760_912_590_556_812_4),
    (1.76, 0x4003_a419_74b1_3d24, 2.455_126_678_141_498_4),
    (66.0, 0x4032_3208_5047_dfe4, 18.195_439_355_418_685),
    (111.0, 0x4034_7406_de0c_75c0, 20.453_229_787_866_576),
    (0.17, 0xc01e_c833_fac3_4605, -7.695_510_786_217_261),
    (0.794_328_234_724_281_5, 0xbff0_0000_0000_0000, -1.0),
    // Whole decibels are whole.
    (1.258_925_411_794_167_3, 0x3ff0_0000_0000_0000, 1.0),
    (1.584_893_192_461_113_4, 0x4000_0000_0000_0000, 2.0),
    (1.995_262_314_968_879_5, 0x4008_0000_0000_0000, 3.0),
    (5.011_872_336_272_723, 0x401c_0000_0000_0000, 7.0),
    (7.943_282_347_242_815e-11, 0xc059_4000_0000_0000, -101.0),
    (3.162_277_660_168_379_5, 0x4014_0000_0000_0000, 5.0),
    (12_345.678, 0x4044_7523_9e0a_4945, 40.915_149_455_092_01),
    (
        0.999_999_999_999_999_9,
        0xbcc1_5f2c_ed38_4f29,
        -4.821_637_332_766_436e-16,
    ),
    (0.95, 0xbfcc_8387_6dc9_32cf, -0.222_763_947_111_522_53),
    (0.818_146, 0xbfeb_e4e6_61b9_aca5, -0.871_691_885_823_925_1),
    (0.697_5, 0xbff9_086d_d81a_250b, -1.564_557_880_543_648_4),
    (1e-300, 0xc0a7_7000_0000_0000, -3000.0),
    (1e300, 0x40a7_7000_0000_0000, 3000.0),
    (5e-324, 0xc0a9_421f_d293_1451, -3_233.062_153_431_158),
    // One whose last bit rests on the last term of the series.
    (1.257_33, 0x3fef_d2e2_85ab_61a2, 0.994_492_779_801_522_4),
];

/// How many doubles apart two finite figures of one sign are.
fn ulps_apart(a: f64, b: f64) -> u64 {
    if a == b {
        return 0;
    }
    assert_eq!(
        a.is_sign_negative(),
        b.is_sign_negative(),
        "{a:?} and {b:?}"
    );
    a.to_bits().abs_diff(b.to_bits())
}

#[test]
fn lin_and_db_give_the_same_bits_on_every_platform() {
    for &(x, bits, truth) in LIN {
        let got = lin(x);
        assert_eq!(got.to_bits(), bits, "lin({x:?}) gave {got:?}");
        assert!(
            ulps_apart(got, truth) <= 1,
            "lin({x:?}) gave {got:?}, truly {truth:?}"
        );
    }
    for &(y, bits, truth) in DB {
        let got = db(y);
        assert_eq!(got.to_bits(), bits, "db({y:?}) gave {got:?}");
        assert!(
            ulps_apart(got, truth) <= 1,
            "db({y:?}) gave {got:?}, truly {truth:?}"
        );
    }

    // Whole decades are exact both ways, as far as a double holds a power of
    // ten exactly. Beyond, over the whole range of a double in full
    // precision, `db` still is, and `lin` is within three units in the last
    // place.
    for k in -307..=308 {
        let decade: f64 = format!("1e{k}").parse().unwrap();
        assert_eq!(db(decade), f64::from(10 * k), "db(1e{k})");
        let apart = ulps_apart(lin(f64::from(10 * k)), decade);
        let most = if (-22..=22).contains(&k) { 0 } else { 3 };
        assert!(apart <= most, "lin({}) is {apart} away", 10 * k);
    }

    // The edges.
    assert_eq!(lin(f64::NEG_INFINITY).to_bits(), 0.0f64.to_bits());
    assert_eq!(lin(-4000.0).to_bits(), 0.0f64.to_bits());
    assert_eq!(lin(f64::INFINITY), f64::INFINITY);
    assert_eq!(lin(4000.0), f64::INFINITY);
    assert!(lin(f64::NAN).is_nan());
    assert_eq!(db(0.0), f64::NEG_INFINITY);
    assert_eq!(db(-0.0), f64::NEG_INFINITY);
    assert_eq!(db(f64::INFINITY), f64::INFINITY);
    assert!(db(-1.0).is_nan());
    assert!(db(f64::NAN).is_nan());
}

#[test]
fn lin_and_db_answer_every_input_and_never_panic() {
    // The smallest subnormals either side of zero: a tenth of one rounds to
    // zero, so 10^(x/10) is 1 to the last bit. For the negative ones that
    // tenth is -0, and the remainder it left once indexed past the end of
    // the table: a level a device printed as -5e-324 stopped the engine.
    for n in 1..=4096u64 {
        let tiny = f64::from_bits(n);
        assert_eq!(lin(tiny).to_bits(), 1.0f64.to_bits(), "lin({tiny:e})");
        assert_eq!(lin(-tiny).to_bits(), 1.0f64.to_bits(), "lin(-{tiny:e})");
    }
    assert_eq!(lin(-0.0).to_bits(), 1.0f64.to_bits());

    // The ends of the range: the largest power a double holds, then
    // overflow; the smallest subnormal, then underflow to zero.
    assert!(lin(3_082.5).is_finite());
    assert_eq!(lin(3_082.6), f64::INFINITY);
    assert_eq!(lin(-3_233.0), f64::from_bits(1));
    assert_eq!(lin(-3_240.0).to_bits(), 0.0f64.to_bits());

    // Every power of two a double holds, subnormals included, has a finite
    // level, each above the last.
    let mut below = f64::NEG_INFINITY;
    for n in 0..2098u64 {
        // 2^(n - 1074): the 52 subnormal powers, then one per exponent.
        let power = if n < 52 {
            f64::from_bits(1 << n)
        } else {
            f64::from_bits((n - 51) << 52)
        };
        let level = db(power);
        assert!(
            level.is_finite() && level > below,
            "db({power:e}) gave {level:?}"
        );
        below = level;
    }
    assert_eq!(db(f64::MAX), 3_082.547_155_599_167_6);
}

#[test]
fn a_threshold_met_exactly_is_met() {
    // 20 dB on paper: a signal of -61.1 dBm over a noise of -81.1 dBm. In
    // floating point the difference lands under 20.
    let snr = -61.1 - -81.1;
    assert!(snr < 20.0, "the premise of this test: {snr:?}");
    assert_eq!(hundredths(snr), Some(2000));
    assert!(meets(snr, 20.0));
    // A threshold with decimals is held the same way: 0.1 + 0.7 is
    // 0.7999999999999999.
    assert!(meets(0.1 + 0.7, 0.8));

    // A hundredth under is under, and a hundredth over is over.
    assert!(!meets(snr - 0.01, 20.0));
    assert!(!meets(19.99, 20.0));
    assert!(meets(20.01, 20.0));
    // Halves go away from zero.
    assert_eq!(hundredths(0.125), Some(13));
    assert_eq!(hundredths(-0.125), Some(-13));

    // A figure that is not a number meets nothing, and no figure meets a
    // threshold that is not one.
    assert_eq!(hundredths(f64::NAN), None);
    assert!(!meets(f64::NAN, -1000.0));
    assert!(!meets(40.0, f64::NAN));
    assert!(!meets(f64::NEG_INFINITY, -1000.0));
}
