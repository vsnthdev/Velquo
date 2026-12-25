# otp-detector

Isolated, on-device OTP detection for Velquo.

This crate is a standalone Rust port of the approach in
[`pinaltech/veil-otp`](https://huggingface.co/pinaltech/veil-otp) v1 (MIT):

1. A deterministic regex candidate finder locates code-shaped tokens (4–10
   digits, spaced/hyphenated groups, alphanumeric codes, short prefixes).
2. Context features around each candidate are hashed into a 16K-slot space
   and scored by a tiny MLP (`PICAOTP1`, pure Rust, no native runtime).

The output is always an exact substring of the message, so the model cannot
invent digits. The bundled model is **retrained on synthetic SMS data** with
the same architecture and feature extractor; the original upstream email
model is kept in `assets/otp-v1.bin` for parity tests.

## Library usage

```rust
use otp_detector::{copyable, Detector};

let detector = Detector::from_embedded()?;
if let Some(found) = detector.detect("... OTP: 157844") {
    println!("{}", copyable(&found.code));
}
```

Useful methods:

- `detector.detect(text)` / `detect_parts(subject, body)` — best candidate
  above the threshold.
- `detector.scores(text)` — score for every candidate (for debugging).
- `detector.codes(subject, body)` — all candidates above the threshold.
- `otp_detector::candidates(text)` — candidates without the model.
- `otp_detector::copyable(code)` — normalize a code for clipboard copy
  (remove spaces/hyphens/prefix, convert non-ASCII digits).

## Test stub

A small stub binary that imports only this crate:

```sh
cargo run --release --manifest-path crates/otp-detector/Cargo.toml --bin otp_stub
# or test one message:
cargo run --release --manifest-path crates/otp-detector/Cargo.toml --bin otp_stub -- "Your OTP is 123456"
```

With no arguments it runs the exact AMEX example plus 500 synthetic SMS
messages with random OTPs and distractors (amounts, card endings, order IDs,
dates, phone numbers, footers).

## Tests

```sh
cargo test --manifest-path crates/otp-detector/Cargo.toml
```

`tests/parity.rs` verifies that candidate selection, feature hashing, vector
normalization and scores match the upstream reference fixtures for the
original v1 model.

## Retraining

```sh
cd crates/otp-detector/training
python3 train_sms.py --messages 50000 --val 2000 --epochs 6 --hidden 32
```

This regenerates `assets/otp-sms-v1.bin` from synthetic SMS templates using
the reference `features.py` and `lexicon.json`.

## Attribution

- Model architecture, feature extraction and runtime format adapted from
  [pinaltech/Picacho](https://github.com/pinaltech/Picacho) and
  [pinaltech/veil-otp](https://huggingface.co/pinaltech/veil-otp) (MIT).
- Original model file `assets/otp-v1.bin` from `pinaltech/veil-otp`.
