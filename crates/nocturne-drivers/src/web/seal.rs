//! A password written with the device's own key, for the makes that want it so.
//!
//! RSA with the padding of PKCS#1 v1.5, which is what the device reads. It
//! hides a password from who only listens; it is no proof of who the device is.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use num_bigint::BigUint;
use serde_json::Value;

/// Shorter than this hides nothing; longer than this no device computes.
const KEY_BITS: std::ops::RangeInclusive<u64> = 1024..=8192;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Unsealed {
    #[error("the device gave no key")]
    NoKey,
    #[error("the device's key is written in a way nobody has described")]
    Unreadable,
    #[error("the device's key has {0} bits, which is not usable")]
    Size(u64),
    #[error("the password is too long for the device's key")]
    TooLong,
    #[error("this computer gave no random numbers")]
    NoRandom,
}

/// The public key of a device, as it gave it.
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    exponent: BigUint,
    modulus: BigUint,
    /// Goes along with what was written with it.
    pub as_given: Value,
}

impl Key {
    /// Reads `{RSAPublicKeyE, RSAPublicKeyN}`. Both are hex; some recorders
    /// write the exponent in decimal. `65537` could be read as either, and is
    /// the decimal spelling; what is neither of the two known is not guessed.
    pub fn read(given: &Value) -> Result<Key, Unsealed> {
        let text = |name: &str| {
            given
                .get(name)
                .and_then(super::tree::said)
                .filter(|text| !text.is_empty())
                .ok_or(Unsealed::NoKey)
        };
        let exponent = match text("RSAPublicKeyE")?.as_str() {
            "65537" | "010001" | "10001" => BigUint::from(65_537_u32),
            _ => return Err(Unsealed::Unreadable),
        };
        let modulus = text("RSAPublicKeyN")?;
        if modulus.len() > 4096 {
            return Err(Unsealed::Unreadable);
        }
        let modulus = BigUint::parse_bytes(modulus.as_bytes(), 16).ok_or(Unsealed::Unreadable)?;
        if !KEY_BITS.contains(&modulus.bits()) {
            return Err(Unsealed::Size(modulus.bits()));
        }
        Ok(Key {
            exponent,
            modulus,
            as_given: given.clone(),
        })
    }

    /// Base64 of the password written with this key.
    pub fn seal(&self, secret: &str) -> Result<String, Unsealed> {
        let size = self.modulus.bits().div_ceil(8) as usize;
        let secret = secret.as_bytes();
        // 00 02, at least eight random bytes, 00.
        let padding = size
            .checked_sub(secret.len() + 3)
            .filter(|padding| *padding >= 8)
            .ok_or(Unsealed::TooLong)?;
        let mut block = vec![0_u8; size];
        block[1] = 2;
        for byte in &mut block[2..2 + padding] {
            // A zero would end the padding.
            while *byte == 0 {
                getrandom::fill(std::slice::from_mut(byte)).map_err(|_| Unsealed::NoRandom)?;
            }
        }
        block[3 + padding..].copy_from_slice(secret);
        let sealed = BigUint::from_bytes_be(&block).modpow(&self.exponent, &self.modulus);
        let bytes = sealed.to_bytes_be();
        let mut whole = vec![0_u8; size - bytes.len()];
        whole.extend(bytes);
        Ok(STANDARD.encode(whole))
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use serde_json::json;

    /// A key made for these tests with `openssl genrsa 1024` and used nowhere.
    pub const N: &str = include_str!("testkey/n.hex");
    const D: &str = include_str!("testkey/d.hex");

    pub fn open(sealed: &str) -> Vec<u8> {
        let number = |text: &str| BigUint::parse_bytes(text.trim().as_bytes(), 16).expect("hex");
        let sealed = STANDARD.decode(sealed).expect("base64");
        let (n, d) = (number(N), number(D));
        assert_eq!(sealed.len(), 128);
        let block = BigUint::from_bytes_be(&sealed).modpow(&d, &n).to_bytes_be();
        assert_eq!(block.len(), 127);
        assert_eq!(block[0], 2);
        let end = block
            .iter()
            .position(|byte| *byte == 0)
            .expect("the end of the padding");
        assert!(end >= 9, "at least eight bytes of padding");
        block[end + 1..].to_vec()
    }

    #[test]
    fn what_was_written_with_the_devices_key_is_read_by_the_device() {
        for exponent in ["010001", "65537"] {
            let given = json!({"RSAPublicKeyE": exponent, "RSAPublicKeyN": N.trim()});
            let key = Key::read(&given).expect("a key");
            for secret in ["12345678", "a b&c=d\"<é", ""] {
                assert_eq!(open(&key.seal(secret).expect("sealed")), secret.as_bytes());
            }
            assert_ne!(key.seal("x"), key.seal("x"), "the padding is new each time");
        }
    }

    #[test]
    fn a_key_in_a_third_spelling_is_refused_and_not_guessed() {
        let with = |e: &str, n: &str| Key::read(&json!({"RSAPublicKeyE": e, "RSAPublicKeyN": n}));
        assert_eq!(with("AQAB", N.trim()), Err(Unsealed::Unreadable));
        assert_eq!(with("3", N.trim()), Err(Unsealed::Unreadable));
        assert_eq!(with("010001", "zz"), Err(Unsealed::Unreadable));
        assert_eq!(with("010001", "c5"), Err(Unsealed::Size(8)));
        assert_eq!(Key::read(&json!({})), Err(Unsealed::NoKey));
        let key = with("010001", N.trim()).expect("a key");
        assert_eq!(key.seal(&"x".repeat(118)), Err(Unsealed::TooLong));
        assert!(key.seal(&"x".repeat(117)).is_ok());
    }
}
