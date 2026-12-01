//! Near-valid encodings built from structured input, fed to the other
//! harnesses so that mutations start from an accepted encoding.

use crate::{binary, parse, tagged};
use arbitrary::{Arbitrary, Unstructured};
use ark_serialize::CanonicalSerialize;
use tagged_base64::TaggedBase64;

/// URL-safe base64 alphabet, the allowed tag characters.
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Description of one encoding and its corruptions.
#[derive(Arbitrary, Debug)]
pub struct Input {
    /// Tag bytes, mapped onto the safe alphabet unless `raw_tag` is set.
    tag: Vec<u8>,
    /// Use `tag` bytes as given in the binary encoding, possibly unsafe.
    raw_tag: bool,
    /// Value bytes.
    value: Vec<u8>,
    /// Xored into the correct checksum.
    checksum_xor: u8,
    /// Bytes appended after the checksum.
    trailing: Vec<u8>,
    /// Selects the tag of the raw tagged input.
    tag_selector: u8,
    /// Byte positions (modulo length) and xor masks applied to each encoding.
    flips: Vec<(u16, u8)>,
}

impl Input {
    /// Tag mapped onto the safe alphabet.
    fn safe_tag(&self) -> String {
        self.tag
            .iter()
            .map(|b| char::from(ALPHABET[usize::from(b % 64)]))
            .collect()
    }

    /// Checksum for the safe tag and value, xored with `checksum_xor`.
    fn checksum(&self) -> u8 {
        let tb = TaggedBase64::new(&self.safe_tag(), &self.value).unwrap();
        let mut bytes = Vec::new();
        tb.serialize_compressed(&mut bytes).unwrap();
        bytes.last().unwrap() ^ self.checksum_xor
    }

    /// Canonical binary encoding with checksum, trailing bytes and flips.
    fn canonical(&self) -> Vec<u8> {
        let tag = if self.raw_tag {
            self.tag.clone()
        } else {
            self.safe_tag().into_bytes()
        };
        let mut bytes = Vec::new();
        bytes.extend((tag.len() as u64).to_le_bytes());
        bytes.extend(&tag);
        bytes.extend((self.value.len() as u64).to_le_bytes());
        bytes.extend(&self.value);
        bytes.push(self.checksum());
        bytes.extend(&self.trailing);
        self.flip(bytes)
    }

    /// Text encoding with checksum, trailing bytes and flips.
    fn text(&self) -> Vec<u8> {
        let mut payload = self.value.clone();
        payload.push(self.checksum());
        payload.extend(&self.trailing);
        let text = format!("{}~{}", self.safe_tag(), TaggedBase64::encode_raw(&payload));
        self.flip(text.into_bytes())
    }

    /// Applies the flips to `bytes`.
    fn flip(&self, mut bytes: Vec<u8>) -> Vec<u8> {
        if !bytes.is_empty() {
            for (pos, mask) in &self.flips {
                let len = bytes.len();
                bytes[usize::from(*pos) % len] ^= mask;
            }
        }
        bytes
    }
}

/// Builds the encodings described by `data` and runs every other harness on
/// them. Input too short to describe an encoding is ignored.
pub fn run(data: &[u8]) {
    let Ok(input) = Input::arbitrary_take_rest(Unstructured::new(data)) else {
        return;
    };
    let canonical = input.canonical();
    let text = input.text();

    // bincode wraps the canonical bytes as a byte sequence.
    let mut wrapped = (canonical.len() as u64).to_le_bytes().to_vec();
    wrapped.extend(&canonical);

    binary::run(&canonical);
    binary::run(&wrapped);
    parse::run(&text);

    let with_selector = |selector: u8, rest: &[u8]| [&[selector], rest].concat();
    tagged::run(&with_selector(0, &text));
    tagged::run(&with_selector(1, &wrapped));
    let raw = [&[input.tag_selector][..], &input.value].concat();
    tagged::run(&with_selector(2, &raw));
}

#[cfg(test)]
mod tests {
    #[test]
    fn replays_seed_corpus() {
        crate::replay_seeds("structured", super::run);
    }
}
