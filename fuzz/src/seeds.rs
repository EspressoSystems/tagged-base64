//! Deterministic seed inputs: honest encodings for several tags and value
//! lengths.

use crate::{
    binary::bincode_options,
    seed_dir,
    tagged::{Blob, Case, CofactorPoint, Mode, Nested, Point, OTHER_TAG, TAGS},
};
use ark_bls12_381::{Fr as BlsFr, G1Affine as BlsG1Affine, G1Projective as BlsG1Projective};
use ark_bn254::{Fr, G1Affine, G1Projective};
use ark_ec::{AffineRepr, CurveGroup};
use ark_serialize::CanonicalSerialize;
use bincode::Options;
use std::fs;
use tagged_base64::TaggedBase64;

/// A named seed input.
pub struct Seed {
    /// File name within the target's seed directory.
    pub name: String,
    /// File contents.
    pub bytes: Vec<u8>,
}

/// Produces the seeds of one target.
pub type Generator = fn() -> Vec<Seed>;

/// Targets with generated seeds and their generators.
pub const TARGETS: &[(&str, Generator)] = &[
    ("parse", parse),
    ("binary", binary),
    ("tagged", tagged),
    ("structured", structured),
];

/// Tags of the honest values: empty, short, and one using every character class.
const SEED_TAGS: [&str; 3] = ["", "KEY", "a-b_c-D9"];

/// Value lengths of the honest values.
const SEED_LENS: [usize; 6] = [0, 1, 31, 32, 33, 1000];

/// Rewrites the seed directory of every target.
pub fn write_all() {
    for (target, generate) in TARGETS {
        let dir = seed_dir(target);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for seed in generate() {
            fs::write(dir.join(seed.name), seed.bytes).unwrap();
        }
    }
}

/// `len` deterministic bytes.
fn pattern(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i * 7 + len) as u8).collect()
}

/// Honest `TaggedBase64` values with their file-name stem.
fn honest() -> Vec<(String, TaggedBase64)> {
    let mut values = Vec::new();
    for (t, tag) in SEED_TAGS.iter().enumerate() {
        for len in SEED_LENS {
            let tb = TaggedBase64::new(tag, &pattern(len)).unwrap();
            values.push((format!("tag{t}_len{len}"), tb));
        }
    }
    values
}

/// Seeds for `parse`: text and JSON string literal.
pub fn parse() -> Vec<Seed> {
    let mut seeds = Vec::new();
    for (name, tb) in honest() {
        let text = tb.to_string();
        seeds.push(Seed {
            name: format!("{name}.txt"),
            bytes: text.clone().into_bytes(),
        });
        seeds.push(Seed {
            name: format!("{name}.json"),
            bytes: serde_json::to_vec(&text).unwrap(),
        });
    }
    seeds
}

/// Seeds for `binary`: canonical, bincode, postcard and CBOR encodings.
pub fn binary() -> Vec<Seed> {
    let mut seeds = Vec::new();
    for (name, tb) in honest() {
        let mut canonical = Vec::new();
        tb.serialize_compressed(&mut canonical).unwrap();
        let mut cbor = Vec::new();
        ciborium::into_writer(&tb, &mut cbor).unwrap();
        seeds.extend([
            Seed {
                name: format!("{name}.canonical"),
                bytes: canonical,
            },
            Seed {
                name: format!("{name}.bincode"),
                bytes: bincode_options().serialize(&tb).unwrap(),
            },
            Seed {
                name: format!("{name}.postcard"),
                bytes: postcard::to_stdvec(&tb).unwrap(),
            },
            Seed {
                name: format!("{name}.cbor"),
                bytes: cbor,
            },
        ]);
    }
    seeds
}

/// All entry-point inputs of `value`: text, JSON string literal, bincode and
/// raw value bytes.
fn tagged_inputs<T: Case>(name: &str, value: &T) -> Vec<Seed> {
    let tb: TaggedBase64 = value.clone().into();
    let tag_index = TAGS.iter().position(|t| *t == T::tag()).unwrap() as u8;
    let text = value.to_string();
    vec![
        Seed {
            name: format!("{name}.text"),
            bytes: [&[Mode::Text as u8][..], text.as_bytes()].concat(),
        },
        Seed {
            name: format!("{name}.json"),
            bytes: [&[Mode::Text as u8][..], &serde_json::to_vec(&text).unwrap()].concat(),
        },
        Seed {
            name: format!("{name}.bincode"),
            bytes: [
                &[Mode::Bincode as u8][..],
                &bincode_options().serialize(value).unwrap(),
            ]
            .concat(),
        },
        Seed {
            name: format!("{name}.raw"),
            bytes: [&[Mode::Raw as u8, tag_index][..], &tb.value()].concat(),
        },
    ]
}

/// Honest `Point` values with their file-name stem.
fn points() -> Vec<(String, Point)> {
    let generator = G1Affine::generator();
    [
        G1Affine::zero(),
        generator,
        (G1Projective::from(generator) * Fr::from(12345u64)).into_affine(),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, point)| (format!("point{i}"), Point(point)))
    .collect()
}

/// Honest `CofactorPoint` values with their file-name stem: identity,
/// generator and a multiple of it, all in the prime-order subgroup.
fn cofactor_points() -> Vec<(String, CofactorPoint)> {
    let generator = BlsG1Affine::generator();
    [
        BlsG1Affine::zero(),
        generator,
        (BlsG1Projective::from(generator) * BlsFr::from(12345u64)).into_affine(),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, point)| (format!("bls{i}"), CofactorPoint(point)))
    .collect()
}

/// Honest `Blob` values with their file-name stem.
fn blobs() -> Vec<(String, Blob)> {
    SEED_LENS
        .into_iter()
        .map(|len| {
            let scalar = Fr::from(len as u64 + 1);
            (
                format!("blob_len{len}"),
                Blob {
                    scalar,
                    data: pattern(len),
                },
            )
        })
        .collect()
}

/// Honest `Nested` values with their file-name stem.
fn nesteds() -> Vec<(String, Nested)> {
    let mut values: Vec<_> = SEED_LENS
        .into_iter()
        .map(|len| {
            let inner = vec![pattern(len), vec![], pattern(len / 2 + 1)];
            (format!("nested_len{len}"), Nested(inner))
        })
        .collect();
    values.push(("nested_empty".into(), Nested(vec![])));
    values
}

/// Valid blob bytes selected under the tag of no harness type.
fn wrong_tag() -> Seed {
    let blob: TaggedBase64 = Blob {
        scalar: Fr::from(1u64),
        data: pattern(32),
    }
    .into();
    Seed {
        name: "wrong_tag.raw".into(),
        bytes: [&[Mode::Raw as u8, OTHER_TAG][..], &blob.value()].concat(),
    }
}

/// Seeds for `tagged`: honest values of the three types, plus valid blob bytes
/// under the wrong tag.
pub fn tagged() -> Vec<Seed> {
    let mut seeds = Vec::new();
    for (name, value) in points() {
        seeds.extend(tagged_inputs(&name, &value));
    }
    for (name, value) in cofactor_points() {
        seeds.extend(tagged_inputs(&name, &value));
    }
    for (name, value) in blobs() {
        seeds.extend(tagged_inputs(&name, &value));
    }
    for (name, value) in nesteds() {
        seeds.extend(tagged_inputs(&name, &value));
    }
    seeds.push(wrong_tag());
    seeds
}

/// Seeds for `structured`: pseudo-random bytes of several sizes.
pub fn structured() -> Vec<Seed> {
    [16, 64, 256, 1200]
        .into_iter()
        .map(|len| Seed {
            name: format!("bytes{len}"),
            bytes: (0..len as u32)
                .map(|i| (i.wrapping_mul(2654435761) >> 13) as u8)
                .collect(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ark_serialize::{CanonicalDeserialize, Compress, Validate};

    #[test]
    fn committed_seeds_are_current() {
        for (target, generate) in TARGETS {
            let seeds = generate();
            let dir = seed_dir(target);
            assert_eq!(
                fs::read_dir(&dir).unwrap().count(),
                seeds.len(),
                "{target}: run `cargo run --example seed`"
            );
            for seed in seeds {
                let committed = fs::read(dir.join(&seed.name)).unwrap();
                assert!(
                    committed == seed.bytes,
                    "{target}/{}: run `cargo run --example seed`",
                    seed.name
                );
            }
        }
    }

    /// Reads the committed seed `name` of `target`.
    fn read(target: &str, name: &str) -> Vec<u8> {
        fs::read(seed_dir(target).join(name)).unwrap_or_else(|e| panic!("{target}/{name}: {e}"))
    }

    /// Every honest `parse` and `binary` seed decodes to its source value
    /// through its own entry point, so a decoder rejecting honest input fails.
    #[test]
    fn honest_tagged_base64_seeds_decode() {
        for (name, tb) in honest() {
            let text = String::from_utf8(read("parse", &format!("{name}.txt"))).unwrap();
            assert_eq!(TaggedBase64::parse(&text).unwrap(), tb, "{name} parse");
            assert_eq!(text.parse::<TaggedBase64>().unwrap(), tb, "{name} FromStr");
            let json = read("parse", &format!("{name}.json"));
            assert_eq!(serde_json::from_slice::<TaggedBase64>(&json).unwrap(), tb);

            let canonical = read("binary", &format!("{name}.canonical"));
            for compress in [Compress::Yes, Compress::No] {
                for validate in [Validate::Yes, Validate::No] {
                    let mut reader = &canonical[..];
                    let decoded =
                        TaggedBase64::deserialize_with_mode(&mut reader, compress, validate)
                            .unwrap();
                    let mode = (compress == Compress::Yes, validate == Validate::Yes);
                    assert_eq!(
                        decoded, tb,
                        "{name} canonical, (compressed, checked)={mode:?}"
                    );
                    assert!(reader.is_empty(), "{name} canonical trailing bytes");
                }
            }
            let bytes = read("binary", &format!("{name}.bincode"));
            let decoded = bincode_options().deserialize::<TaggedBase64>(&bytes);
            assert_eq!(decoded.unwrap(), tb, "{name} bincode");
            let bytes = read("binary", &format!("{name}.postcard"));
            assert_eq!(postcard::from_bytes::<TaggedBase64>(&bytes).unwrap(), tb);
            let bytes = read("binary", &format!("{name}.cbor"));
            assert_eq!(
                ciborium::from_reader::<TaggedBase64, _>(&bytes[..]).unwrap(),
                tb
            );
        }
    }

    /// Decodes the four committed seeds of `value` and compares to `value`.
    fn assert_tagged_seeds_decode<T: Case>(name: &str, value: &T) {
        let tag_name = |ext: &str| format!("{name}.{ext}");
        let text = read("tagged", &tag_name("text"));
        assert_eq!(text[0], Mode::Text as u8);
        let text = std::str::from_utf8(&text[1..]).unwrap();
        assert_eq!(&T::from_str(text).ok().unwrap(), value, "{name} FromStr");

        let json = read("tagged", &tag_name("json"));
        assert_eq!(json[0], Mode::Text as u8);
        let decoded = serde_json::from_slice::<T>(&json[1..]).unwrap();
        assert_eq!(&decoded, value, "{name} JSON");

        let bytes = read("tagged", &tag_name("bincode"));
        assert_eq!(bytes[0], Mode::Bincode as u8);
        let decoded = bincode_options().deserialize::<T>(&bytes[1..]).unwrap();
        assert_eq!(&decoded, value, "{name} bincode");

        let raw = read("tagged", &tag_name("raw"));
        assert_eq!(raw[0], Mode::Raw as u8);
        let tb = TaggedBase64::new(TAGS[usize::from(raw[1])], &raw[2..]).unwrap();
        assert_eq!(&T::try_from(&tb).ok().unwrap(), value, "{name} TryFrom");
    }

    /// Every honest `tagged` seed decodes to its source value in every entry
    /// point, and the wrong-tag seed is rejected by every type.
    #[test]
    fn honest_tagged_seeds_decode() {
        for (name, value) in points() {
            assert_tagged_seeds_decode(&name, &value);
        }
        for (name, value) in cofactor_points() {
            assert_tagged_seeds_decode(&name, &value);
        }
        for (name, value) in blobs() {
            assert_tagged_seeds_decode(&name, &value);
        }
        for (name, value) in nesteds() {
            assert_tagged_seeds_decode(&name, &value);
        }
        let raw = read("tagged", "wrong_tag.raw");
        let tb = TaggedBase64::new(TAGS[usize::from(raw[1])], &raw[2..]).unwrap();
        assert!(Point::try_from(&tb).is_err());
        assert!(CofactorPoint::try_from(&tb).is_err());
        assert!(Blob::try_from(&tb).is_err());
        assert!(Nested::try_from(&tb).is_err());
    }
}
