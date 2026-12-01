//! Deterministic seed inputs: honest encodings for several tags and value
//! lengths.

use crate::{
    binary::bincode_options,
    seed_dir,
    tagged::{Blob, Case, Mode, Nested, Point, TAGS},
};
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

/// All three entry-point inputs of `value`: text, bincode and raw value bytes.
fn tagged_inputs<T: Case>(name: &str, value: &T) -> Vec<Seed> {
    let tb = value.clone().into();
    let selector = |mode: Mode| mode as u8;
    let tag_index = TAGS.iter().position(|t| *t == T::tag()).unwrap() as u8;
    vec![
        Seed {
            name: format!("{name}.text"),
            bytes: [&[selector(Mode::Text)][..], value.to_string().as_bytes()].concat(),
        },
        Seed {
            name: format!("{name}.bincode"),
            bytes: [
                &[selector(Mode::Bincode)][..],
                &bincode_options().serialize(value).unwrap(),
            ]
            .concat(),
        },
        Seed {
            name: format!("{name}.raw"),
            bytes: [&[selector(Mode::Raw), tag_index][..], &tb.value()].concat(),
        },
    ]
}

/// Seeds for `tagged`: honest values of the three types, plus the same raw
/// value under the wrong tag.
pub fn tagged() -> Vec<Seed> {
    let mut seeds = Vec::new();
    let generator = G1Affine::generator();
    let points = [
        G1Affine::zero(),
        generator,
        (G1Projective::from(generator) * Fr::from(12345u64)).into_affine(),
    ];
    for (i, point) in points.into_iter().enumerate() {
        seeds.extend(tagged_inputs(&format!("point{i}"), &Point(point)));
    }
    for len in SEED_LENS {
        let blob = Blob {
            scalar: Fr::from(len as u64 + 1),
            data: pattern(len),
        };
        seeds.extend(tagged_inputs(&format!("blob_len{len}"), &blob));
        let nested = Nested(vec![pattern(len), vec![], pattern(len / 2 + 1)]);
        seeds.extend(tagged_inputs(&format!("nested_len{len}"), &nested));
    }
    seeds.push(Seed {
        name: "empty_nested.raw".into(),
        bytes: tagged_inputs("x", &Nested(vec![])).pop().unwrap().bytes,
    });
    // Valid blob bytes under the nested tag.
    let blob = TaggedBase64::from(Blob {
        scalar: Fr::from(1u64),
        data: pattern(32),
    });
    seeds.push(Seed {
        name: "wrong_tag.raw".into(),
        bytes: [&[Mode::Raw as u8, 3][..], &blob.value()].concat(),
    });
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
}
