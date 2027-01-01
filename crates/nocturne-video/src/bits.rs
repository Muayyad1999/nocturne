//! Bits and the numbers H.264 and H.265 write with them (Exp-Golomb codes,
//! ITU-T H.264 9.1), and the bytes both put between start codes so that no
//! picture data looks like one ("emulation prevention", 7.4.1).

/// Reads bits, the most significant of each byte first. Every read says
/// `None` past the end: a parameter set is data from a device.
pub(crate) struct BitReader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> BitReader<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    /// The position in bits from the start.
    pub(crate) fn at(&self) -> usize {
        self.at
    }

    pub(crate) fn flag(&mut self) -> Option<bool> {
        let byte = self.bytes.get(self.at / 8)?;
        let bit = byte >> (7 - self.at % 8) & 1;
        self.at += 1;
        Some(bit == 1)
    }

    /// `count` bits, 32 at most.
    pub(crate) fn bits(&mut self, count: u32) -> Option<u32> {
        debug_assert!(count <= 32);
        let mut value = 0_u64;
        for _ in 0..count {
            value = value << 1 | u64::from(self.flag()?);
        }
        u32::try_from(value).ok()
    }

    pub(crate) fn skip(&mut self, count: usize) -> Option<()> {
        self.at = self.at.checked_add(count)?;
        (self.at <= self.bytes.len() * 8).then_some(())
    }

    /// An unsigned Exp-Golomb number, `ue(v)`.
    pub(crate) fn ue(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while !self.flag()? {
            zeros += 1;
            // The largest value either standard allows is 2^32 - 2.
            if zeros > 31 {
                return None;
            }
        }
        let rest = self.bits(zeros)?;
        ((1_u64 << zeros) - 1)
            .checked_add(u64::from(rest))
            .and_then(|value| u32::try_from(value).ok())
    }

    /// A signed Exp-Golomb number, `se(v)`.
    pub(crate) fn se(&mut self) -> Option<i32> {
        let code = i64::from(self.ue()?);
        let value = (code + 1) / 2;
        i32::try_from(if code % 2 == 1 { value } else { -value }).ok()
    }
}

/// Writes what [`BitReader`] reads.
#[derive(Default)]
pub(crate) struct BitWriter {
    bytes: Vec<u8>,
    /// Bits used of the last byte; 0 when it is full or there is none.
    used: u32,
}

impl BitWriter {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn flag(&mut self, bit: bool) {
        if self.used == 0 {
            self.bytes.push(0);
        }
        if bit && let Some(last) = self.bytes.last_mut() {
            *last |= 0x80 >> self.used;
        }
        self.used = (self.used + 1) % 8;
    }

    /// The lowest `count` bits of `value`.
    pub(crate) fn bits(&mut self, value: u32, count: u32) {
        for bit in (0..count).rev() {
            self.flag(value >> bit & 1 == 1);
        }
    }

    pub(crate) fn ue(&mut self, value: u32) {
        let code = u64::from(value) + 1;
        let length = 64 - code.leading_zeros();
        for _ in 1..length {
            self.flag(false);
        }
        for bit in (0..length).rev() {
            self.flag(code >> bit & 1 == 1);
        }
    }

    /// Zero bits up to the end of the byte.
    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn zeros_to_byte(&mut self) {
        self.used = 0;
    }

    /// Whole bytes, at the beginning of a byte.
    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn bytes(&mut self, bytes: &[u8]) {
        debug_assert_eq!(self.used, 0);
        self.bytes.extend_from_slice(bytes);
    }

    /// `count` bits of `from`, beginning at its bit `start`.
    pub(crate) fn copy(&mut self, from: &[u8], start: usize, count: usize) {
        let mut reader = BitReader {
            bytes: from,
            at: start,
        };
        for _ in 0..count {
            let Some(bit) = reader.flag() else { return };
            self.flag(bit);
        }
    }

    /// The end of every parameter set and slice: a one, then zeros up to the
    /// end of the byte.
    pub(crate) fn finish(mut self) -> Vec<u8> {
        self.flag(true);
        self.bytes
    }

    /// What was written, for whoever wrote that last bit itself.
    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

/// What is left of a side of a picture when the two edges nobody is to see are
/// cut off, each counted in steps. `None` when nothing is left.
pub(crate) fn without_edges(whole: u32, cut: [u32; 2], step: u32) -> Option<u32> {
    let cut = (u64::from(cut[0]) + u64::from(cut[1])) * u64::from(step);
    let left = u64::from(whole).checked_sub(cut)?;
    u32::try_from(left).ok().filter(|&left| left > 0)
}

/// Takes out the 3 of every `00 00 03`.
pub(crate) fn without_emulation(unit: &[u8]) -> Vec<u8> {
    let mut plain = Vec::with_capacity(unit.len());
    let mut zeros = 0;
    for &byte in unit {
        if zeros >= 2 && byte == 3 {
            zeros = 0;
            continue;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        plain.push(byte);
    }
    plain
}

/// Puts a 3 behind every two zero bytes that a byte below 4 would follow.
/// Sets and slices end in a bit that is one, so none ends in a zero byte,
/// which would need another 3.
pub(crate) fn with_emulation(plain: &[u8]) -> Vec<u8> {
    let mut unit = Vec::with_capacity(plain.len() + plain.len() / 128 + 1);
    let mut zeros = 0;
    for &byte in plain {
        if zeros >= 2 && byte <= 3 {
            unit.push(3);
            zeros = 0;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        unit.push(byte);
    }
    unit
}

/// Cuts a run of units at its start codes (`00 00 01`, with any number of
/// zeros before): how `.dav` files hold them, and how some cameras pack
/// several into one packet, the first of them without a code. Without any it is
/// one unit.
pub(crate) fn units(run: &[u8]) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
    let mut begin = 0;
    let mut over = false;
    std::iter::from_fn(move || {
        while !over {
            let next = after_code(run, begin);
            let mut end = match next {
                // Up to the start code itself, three bytes back.
                Some(next) => next - 3,
                None => {
                    over = true;
                    run.len()
                }
            };
            // Zeros before a start code, or at the end, belong to no unit.
            while end > begin && run[end - 1] == 0 {
                end -= 1;
            }
            let found = begin..end;
            begin = next.unwrap_or(run.len());
            if !found.is_empty() {
                return Some(found);
            }
        }
        None
    })
}

/// The place behind the next start code from `from` on.
fn after_code(run: &[u8], from: usize) -> Option<usize> {
    let mut at = from;
    // Steps of three: whatever is neither 0 nor 1 cannot be the end of a code.
    while let Some(&third) = run.get(at + 2) {
        match third {
            1 if run[at] == 0 && run[at + 1] == 0 => return Some(at + 3),
            0 => at += 1,
            _ => at += 3,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_come_back_as_they_were_written() {
        let numbers = [0, 1, 2, 3, 7, 8, 29, 255, 65_535, u32::MAX - 1];
        let mut writer = BitWriter::new();
        writer.flag(true);
        for number in numbers {
            writer.ue(number);
            writer.bits(number, 32);
        }
        let bytes = writer.finish();
        let mut reader = BitReader::new(&bytes);
        assert_eq!(reader.flag(), Some(true));
        for number in numbers {
            assert_eq!(reader.ue(), Some(number));
            assert_eq!(reader.bits(32), Some(number));
        }
        assert_eq!(reader.flag(), Some(true), "the bit that ends it");
        assert_eq!(reader.bits(9), None, "nothing is read past the end");

        let mut reader = BitReader::new(&bytes);
        assert_eq!(reader.skip(bytes.len() * 8), Some(()));
        assert_eq!(reader.skip(1), None, "nor passed over");
    }

    #[test]
    fn signed_numbers_follow_the_table_of_the_standard() {
        // H.264, table 9-3: 0, 1, -1, 2, -2 …
        let mut writer = BitWriter::new();
        (0..7).for_each(|code| writer.ue(code));
        let bytes = writer.finish();
        let mut reader = BitReader::new(&bytes);
        for expected in [0, 1, -1, 2, -2, 3, -3] {
            assert_eq!(reader.se(), Some(expected));
        }
        // Thirty-two zeros are no number of either standard.
        assert_eq!(BitReader::new(&[0, 0, 0, 0, 0xff, 0xff, 0xff]).ue(), None);
    }

    #[test]
    fn what_looks_like_a_start_code_is_broken_up_and_put_together_again() {
        for plain in [
            &[0, 0, 0, 0x80][..],
            &[0, 0, 1],
            &[0, 0, 2],
            &[0, 0, 3],
            &[0, 0, 4],
            &[1, 0, 0, 0, 0, 0, 1, 9],
            &[],
        ] {
            let unit = with_emulation(plain);
            assert!(
                !unit.windows(3).any(|w| w[0] == 0 && w[1] == 0 && w[2] < 3),
                "{plain:?} became {unit:?}"
            );
            assert_eq!(without_emulation(&unit), plain);
        }
    }

    #[test]
    fn a_run_is_cut_at_its_start_codes_whatever_their_length() {
        let cut = |run: &[u8]| units(run).map(|r| run[r].to_vec()).collect::<Vec<_>>();
        let two = vec![vec![0x67, 1, 2], vec![0x68, 3]];
        assert_eq!(cut(&[0, 0, 0, 1, 0x67, 1, 2, 0, 0, 1, 0x68, 3]), two);
        assert_eq!(
            cut(&[0, 0, 1, 0x67, 1, 2, 0, 0, 0, 0, 1, 0x68, 3, 0, 0]),
            two
        );
        assert_eq!(
            cut(&[0x67, 1, 2, 0, 0, 0, 1, 0x68, 3]),
            two,
            "the first without a code"
        );
        assert_eq!(
            cut(&[0x65, 0, 0, 2]),
            [vec![0x65, 0, 0, 2]],
            "one, without a code"
        );
        assert_eq!(
            cut(&[0, 0, 1, 0, 0, 1, 7]),
            [vec![7]],
            "an empty one is none"
        );
        assert_eq!(cut(&[]), Vec::<Vec<u8>>::new());
        assert_eq!(cut(&[0, 0, 1]), Vec::<Vec<u8>>::new());
    }
}
