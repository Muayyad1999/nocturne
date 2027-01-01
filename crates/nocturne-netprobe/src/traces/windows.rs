//! The first answer of Windows file sharing (MS-SMB2, 2.2.3 and 2.2.4). What comes after it begins
//! a login, and that is not done here.

use nocturne_identify::Observation;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::{Dial, Fail, Limits, Told, open};
use crate::util;

pub(super) const PORT: u16 = 445;
const HEAD: usize = 64;
const DIALECTS: [u16; 5] = [0x0202, 0x0210, 0x0300, 0x0302, 0x0311];
/// The longest honest answer: a token of a few hundred bytes after the fixed part.
const ANSWER_MAX: usize = 64 * 1024;

pub(crate) fn question() -> Vec<u8> {
    let mut head = vec![0u8; HEAD];
    head[..4].copy_from_slice(b"\xfeSMB");
    head[4] = 64;
    // One credit, or some servers answer nothing.
    head[14] = 1;

    // 36 bytes as the structure is counted, the dialects, and two things version 3.1.1 wants to
    // hear: which hash guards this talk, and which ciphers could follow it.
    let mut body = vec![36, 0, DIALECTS.len() as u8, 0, 1, 0, 0, 0, 0x40, 0, 0, 0];
    body.extend_from_slice(&util::random_u64().to_le_bytes());
    body.extend_from_slice(&util::random_u64().to_le_bytes());
    let dialects: Vec<u8> = DIALECTS
        .iter()
        .flat_map(|dialect| dialect.to_le_bytes())
        .collect();
    let contexts_at = (HEAD + 36 + dialects.len()).next_multiple_of(8);
    body.extend_from_slice(&(contexts_at as u32).to_le_bytes());
    body.extend_from_slice(&[2, 0, 0, 0]);
    body.extend_from_slice(&dialects);
    body.resize(contexts_at - HEAD, 0);
    // SHA-512, with 32 bytes of salt.
    body.extend_from_slice(&[1, 0, 38, 0, 0, 0, 0, 0, 1, 0, 32, 0, 1, 0]);
    for _ in 0..4 {
        body.extend_from_slice(&util::random_u64().to_le_bytes());
    }
    body.resize(body.len().next_multiple_of(8), 0);
    // AES-128-GCM and AES-128-CCM.
    body.extend_from_slice(&[2, 0, 6, 0, 0, 0, 0, 0, 2, 0, 2, 0, 1, 0]);

    let length = (head.len() + body.len()) as u32;
    let mut out = length.to_be_bytes().to_vec();
    out.append(&mut head);
    out.append(&mut body);
    out
}

pub(super) async fn ask(
    dial: &dyn Dial,
    limits: &Limits,
    at: i64,
    via: &str,
) -> Result<Told, Fail> {
    let mut stream = open(dial, limits, PORT).await?;
    let work = async {
        stream.write_all(&question()).await?;
        stream.flush().await?;
        let length = stream.read_u32().await? as usize & 0x00ff_ffff;
        let mut answer = vec![0; length.min(ANSWER_MAX)];
        stream.read_exact(&mut answer).await?;
        Ok::<_, std::io::Error>(answer)
    };
    let answer = match tokio::time::timeout(limits.answer(), work).await {
        Ok(Ok(answer)) => answer,
        Ok(Err(error)) => return Err(Fail::of(&error)),
        Err(_) => {
            return Err(Fail::silent(
                "it took the question and gave no answer in time",
            ));
        }
    };
    read(&answer, at, via).map(Told::answered)
}

pub(crate) fn read(answer: &[u8], at: i64, via: &str) -> Result<Vec<Observation>, Fail> {
    if !answer.starts_with(b"\xfeSMB") {
        return Err(Fail::broken("it does not speak file sharing as we know it"));
    }
    let body = answer.get(HEAD..).unwrap_or_default();
    let dialect = body
        .get(4..6)
        .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
        .filter(|_| answer.get(8..12) == Some(&[0; 4]))
        .ok_or_else(|| Fail::broken("it refuses the first question of file sharing"))?;
    let name = match dialect {
        0x0202 => "SMB 2.0.2",
        0x0210 => "SMB 2.1",
        0x0300 => "SMB 3.0",
        0x0302 => "SMB 3.0.2",
        0x0311 => "SMB 3.1.1",
        _ => return Err(Fail::broken("it speaks a file sharing we never offered")),
    };
    let mut seen = vec![Observation::value("smb.dialect", name, at, via)];
    if let Some(number) = body
        .get(8..24)
        .filter(|number| number.iter().any(|b| *b != 0))
    {
        seen.push(Observation::value("smb.guid", guid(number), at, via));
    }
    Ok(seen)
}

/// The number in the spelling Windows shows it: the first three parts turned round.
fn guid(bytes: &[u8]) -> String {
    let order = [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15];
    let digits = hex::encode(order.map(|at| bytes[at]));
    [
        &digits[..8],
        &digits[8..12],
        &digits[12..16],
        &digits[16..20],
        &digits[20..],
    ]
    .join("-")
}
