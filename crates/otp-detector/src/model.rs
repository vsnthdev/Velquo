//! Pure-Rust scorer for `PICAOTP1` model files.
//!
//! Format (little-endian): magic `PICAOTP1`, `dim: u32`, `hidden: u32`,
//! `threshold: f32`, then `dim * hidden` embedding weights, `hidden` bias
//! values, `hidden` output weights and one output bias, all `f32`.
//!
//! Adapted from Picacho's `src/manage/local_ai/runtime.rs` (MIT).

use crate::OtpError;

pub struct NativeModel {
    dim: usize,
    hidden: usize,
    threshold: f32,
    embedding: Vec<f32>,
    bias: Vec<f32>,
    output: Vec<f32>,
    output_bias: f32,
}

impl NativeModel {
    pub fn parse(bytes: &[u8]) -> Result<Self, OtpError> {
        if bytes.len() < 16 || &bytes[..8] != b"PICAOTP1" {
            return Err(OtpError::new("not a PICAOTP1 model file"));
        }
        let u32_at = |at: usize| {
            u32::from_le_bytes(bytes[at..at + 4].try_into().expect("4 bytes")) as usize
        };
        let dim = u32_at(8);
        let hidden = u32_at(12);
        if !dim.is_power_of_two() || dim > 1 << 20 || !(1..=256).contains(&hidden) {
            return Err(OtpError::new("model dimensions are out of range"));
        }
        let floats = dim * hidden + 2 * hidden + 2;
        if bytes.len() != 16 + floats * 4 {
            return Err(OtpError::new("model file is incomplete"));
        }
        let mut values = bytes[16..]
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes(c.try_into().expect("4 bytes")));
        let mut take = |n: usize| -> Vec<f32> { values.by_ref().take(n).collect() };
        let threshold = take(1)[0];
        let embedding = take(dim * hidden);
        let bias = take(hidden);
        let output = take(hidden);
        let output_bias = take(1)[0];
        if !std::iter::once(&threshold)
            .chain(std::iter::once(&output_bias))
            .chain(&embedding)
            .chain(&bias)
            .chain(&output)
            .all(|v| v.is_finite())
        {
            return Err(OtpError::new("model has invalid weights"));
        }
        Ok(Self {
            dim,
            hidden,
            threshold,
            embedding,
            bias,
            output,
            output_bias,
        })
    }

    pub fn threshold(&self) -> f32 {
        self.threshold
    }

    /// Probability that a sparse, L2-normalized feature vector `(index, value)`
    /// describes the positive class (the OTP).
    pub fn score(&self, x: &[(usize, f32)]) -> f32 {
        let mut h = self.bias.clone();
        for &(i, v) in x {
            if i >= self.dim {
                continue;
            }
            let row = &self.embedding[i * self.hidden..(i + 1) * self.hidden];
            for (h, w) in h.iter_mut().zip(row) {
                *h += w * v;
            }
        }
        let z = self.output_bias
            + h.iter()
                .zip(&self.output)
                .map(|(h, w)| h.max(0.) * w)
                .sum::<f32>();
        1. / (1. + (-z).exp())
    }
}
