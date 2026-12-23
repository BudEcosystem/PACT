//! **A part is fitted at its own number format.** A pool that writes
//! `precision.parts.<part>` holds that part's weights at that format, so the
//! memory fit counts them at its bits, as the answer class
//! (`serving::answers`) and the recompute fit (`serving::route`) already read
//! them: `precision.parts.<part>`, then `precision.weights`, then the part's
//! `checkpoint-precision`, then the row's.
//!
//! Fixture: `tests/trees/serving-deferrals-pictures`, whose `decoders` pool
//! writes `parts: {decoder: fp8}` over a 16-bit checkpoint.
//!
//! Mutation, measured: `hardware::terms_of` reading only `precision.weights`
//! and the row for a part (the phase-1 reading) fails this test: the decoder
//! is counted "at 16 bits".

mod serving_support;

use serving_support::*;

fn weights_of(v: &serde_json::Value, pool: &str) -> Vec<String> {
    let p = v["pools"].as_array().unwrap().iter().find(|p| p["name"] == pool).unwrap();
    p["assignment"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|a| a["fit"]["terms"].as_array().unwrap().iter())
        .filter_map(|t| t["what"].as_str())
        .filter(|w| w.starts_with("weights"))
        .map(str::to_string)
        .collect()
}

#[test]
fn a_part_written_at_eight_bits_is_counted_at_eight_bits() {
    let out = compile("tests/trees/serving-deferrals-pictures/deployments/pictures");
    assert!(out.ok(), "{}", out.stderr);
    let v = out.json();
    let decoders = weights_of(&v, "decoders");
    assert_eq!(decoders, vec!["weights of part 'decoder' of 'picture-model-a' (80M at 8 bits)".to_string()], "{decoders:?}");
    // A pool that writes 16 bits for its parts keeps them at 16.
    let painters = weights_of(&v, "painters");
    assert!(painters.iter().all(|w| w.ends_with("at 16 bits)")), "{painters:?}");
}
