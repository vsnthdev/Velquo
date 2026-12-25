//! Isolated, on-device OTP detection.
//!
//! This is a standalone port of [`pinaltech/veil-otp`](https://huggingface.co/pinaltech/veil-otp)
//! v1 (MIT): a deterministic candidate finder plus a hashed bag-of-features
//! MLP that scores each candidate in context. The output is always an exact
//! substring of the message, so the model cannot invent digits.
//!
//! Reference implementation: `pinaltech/Picacho` (MIT),
//! `src/manage/local_ai/otp.rs` and `models/otp/features.py`.

mod model;

use regex::Regex;
use std::fmt;
use std::path::Path;
use std::sync::LazyLock;

pub use model::NativeModel;

/// Error returned when a model file cannot be loaded or parsed.
#[derive(Debug, Clone)]
pub struct OtpError(String);

impl OtpError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for OtpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for OtpError {}

/// The hashed feature space (a power of two).
pub const DIM: usize = 1 << 14;
const WINDOW: usize = 200;
const CONTEXT: usize = 8;
const NEAR: usize = 3;
const SUBJECT_WORDS: usize = 16;
const MAX_CANDIDATES: usize = 40;
const MAX_TEXT: usize = 20_000;

/// 2-4 groups of 3-6 uppercase letters and digits split by hyphens, with a
/// letter in them, or two groups of 3-4 digits split by a space or hyphen,
/// or 4-10 uppercase letters and digits (at least one digit), or 4-10 digits
/// in any script; optionally after a short uppercase prefix and hyphen
/// (`G-123456`).
static CANDIDATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?:^|[^A-Za-z0-9])((?:[A-Z]{1,3}-)?(?:[A-Z0-9]{3,6}(?:-[A-Z0-9]{3,6}){1,3}|\d{3,4}[ \-]\d{3,4}|[A-Z0-9]{4,10}|\d{4,10}))",
    )
    .expect("pattern")
});

/// The two digit groups a code may be split into.
static DIGIT_GROUPS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d{3,4}[ \-]\d{3,4}$").expect("pattern"));

/// Letters, marks, digits and underscores make words.
static WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\p{L}\p{N}\p{M}_]+").expect("pattern"));

/// Cross-language concept stems from the upstream lexicon.
static LEXICON: LazyLock<Vec<(String, Vec<String>)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../assets/lexicon.json")).expect("lexicon")
});

/// The concepts named by any of the words, in lexicon order.
fn concepts(words: &[String]) -> Vec<&'static str> {
    LEXICON
        .iter()
        .filter(|(_, stems)| {
            stems.iter().any(|st| {
                if let Some(whole) = st.strip_prefix('=') {
                    words.iter().any(|w| w == whole)
                } else if let Some(start) = st.strip_prefix('^') {
                    words.iter().any(|w| w.starts_with(start))
                } else {
                    words.iter().any(|w| w.contains(st.as_str()))
                }
            })
        })
        .map(|(name, _)| name.as_str())
        .collect()
}

/// Scripts written without spaces between words.
fn dense(c: char) -> bool {
    matches!(
        u32::from(c),
        0x0E00..=0x0EFF
            | 0x1000..=0x109F
            | 0x1780..=0x17FF
            | 0x3040..=0x30FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0xFF66..=0xFF9F
    )
}

/// A message's text as the model sees it (subject, newline, body).
struct Text {
    subject_len: usize,
    chars: Vec<char>,
}

impl Text {
    fn new(subject: &str, body: &str) -> Self {
        let chars: Vec<char> = subject
            .chars()
            .chain(std::iter::once('\n'))
            .chain(body.chars())
            .take(MAX_TEXT)
            .collect();
        Self {
            subject_len: subject.chars().count(),
            chars,
        }
    }

    fn slice(&self, from: usize, to: usize) -> String {
        self.chars[from.min(self.chars.len())..to.min(self.chars.len())]
            .iter()
            .collect()
    }

    fn at(&self, i: usize) -> Option<char> {
        self.chars.get(i).copied()
    }

    fn candidates(&self) -> Vec<(usize, usize)> {
        self.candidates_within(MAX_CANDIDATES)
    }

    fn candidates_within(&self, most: usize) -> Vec<(usize, usize)> {
        let text: String = self.chars.iter().collect();
        let starts: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
        let char_at = |byte: usize| starts.partition_point(|&b| b < byte);
        let mut out = Vec::new();
        for caps in CANDIDATE.captures_iter(&text) {
            let Some(m) = caps.get(1) else { continue };
            let (s, e) = (char_at(m.start()), char_at(m.end()));
            let code = m.as_str();
            if self.at(e).is_some_and(|c| c.is_ascii_alphanumeric()) {
                continue;
            }
            let core = match code.find('-') {
                Some(p)
                    if (1..=3).contains(&p)
                        && code[..p].bytes().all(|b| b.is_ascii_uppercase()) =>
                {
                    &code[p + 1..]
                }
                _ => code,
            };
            if !core.chars().any(char::is_numeric) {
                continue;
            }
            if core.contains('-')
                && !core.bytes().any(|b| b.is_ascii_uppercase())
                && !DIGIT_GROUPS.is_match(core)
            {
                continue;
            }
            let digit = |c: Option<char>| c.is_some_and(char::is_numeric);
            let before = s.checked_sub(1).and_then(|i| self.at(i));
            let before2 = s.checked_sub(2).and_then(|i| self.at(i));
            let after = self.at(e);
            let after2 = self.at(e + 1);
            if before.is_some_and(|c| "-./:,+".contains(c)) && digit(before2) {
                continue;
            }
            if after.is_some_and(|c| "-./:,".contains(c)) && digit(after2) {
                continue;
            }
            if before == Some('+') {
                continue;
            }
            out.push((s, e));
            if out.len() == most {
                break;
            }
        }
        out
    }

    fn features(&self, subject: &str, start: usize, end: usize) -> Vec<String> {
        let code = self.slice(start, end);
        let left = self.slice(start.saturating_sub(WINDOW), start);
        let right = self.slice(end, end + WINDOW);
        let lw = words(&left, true);
        let lw = &lw[lw.len().saturating_sub(CONTEXT)..];
        let rw = words(&right, true);
        let rw = &rw[..rw.len().min(CONTEXT)];
        let mut f = Vec::new();
        for w in lw {
            f.push(format!("L:{w}"));
            f.push(format!("LP:{}", prefix(w)));
        }
        for w in rw {
            f.push(format!("R:{w}"));
            f.push(format!("RP:{}", prefix(w)));
        }
        for (i, w) in lw[lw.len().saturating_sub(NEAR)..].iter().rev().enumerate() {
            f.push(format!("L{i}:{w}"));
        }
        for (i, w) in rw.iter().take(NEAR).enumerate() {
            f.push(format!("R{i}:{w}"));
        }
        if lw.len() >= 2 {
            f.push(format!("LB:{}_{}", lw[lw.len() - 2], lw[lw.len() - 1]));
        }
        if rw.len() >= 2 {
            f.push(format!("RB:{}_{}", rw[0], rw[1]));
        }
        let lower = |c: Option<char>| -> String {
            c.map(|c| c.to_lowercase().collect()).unwrap_or_default()
        };
        f.push(format!("P:{}", lower(left.trim_end().chars().last())));
        f.push(format!("N:{}", lower(right.trim_start().chars().next())));
        f.push(format!("shape:{}", shape(&code)));
        f.push(format!(
            "len:{}",
            code.chars().filter(|c| c.is_alphanumeric()).count()
        ));
        let core: String = code.chars().filter(|&c| c != ' ' && c != '-').collect();
        f.push(if !core.is_empty() && core.chars().all(char::is_numeric) {
            "kind:digits".into()
        } else {
            "kind:mixed".into()
        });
        if code.contains([' ', '-']) {
            f.push("sep".into());
        }
        let line_start = self.chars[..start]
            .iter()
            .rposition(|&c| c == '\n')
            .map_or(0, |i| i + 1);
        let line_end = self.chars[end..]
            .iter()
            .position(|&c| c == '\n')
            .map_or(self.chars.len(), |i| end + i);
        let line = self.slice(line_start, line_end);
        let line = line.trim();
        if line == code {
            f.push("ownline".into());
        }
        f.push(format!("line:{}", (line.chars().count() / 10).min(10)));
        if start < self.subject_len {
            f.push("insubject".into());
        }
        let sw = words(subject, true);
        let sw = &sw[..sw.len().min(SUBJECT_WORDS)];
        for w in sw {
            f.push(format!("S:{w}"));
            f.push(format!("SP:{}", prefix(w)));
        }
        let near_left = &lw[lw.len().saturating_sub(NEAR)..];
        let near_right = &rw[..rw.len().min(NEAR)];
        for (region, ws) in [
            ("CL", lw),
            ("CR", rw),
            ("CS", sw),
            ("CNL", near_left),
            ("CNR", near_right),
        ] {
            for name in concepts(ws) {
                f.push(format!("{region}:{name}"));
            }
        }
        for (region, t) in [
            ("CWL", left.as_str()),
            ("CWR", right.as_str()),
            ("CWS", subject),
        ] {
            for name in concepts(&words(t, false)) {
                f.push(format!("{region}:{name}"));
            }
        }
        f
    }
}

fn words(text: &str, pairs: bool) -> Vec<String> {
    let lower = text.to_lowercase();
    let mut out = Vec::new();
    for run in WORD.find_iter(&lower) {
        let chars: Vec<char> = run.as_str().chars().collect();
        let mut start = 0;
        for i in 1..=chars.len() {
            if i < chars.len() && dense(chars[i]) == dense(chars[start]) {
                continue;
            }
            let seg = &chars[start..i];
            if pairs && dense(seg[0]) && seg.len() > 1 {
                out.extend(seg.windows(2).map(|w| w.iter().collect::<String>()));
            } else {
                out.push(seg.iter().collect());
            }
            start = i;
        }
    }
    out
}

fn prefix(w: &str) -> String {
    w.chars().take(4).collect()
}

fn shape(code: &str) -> String {
    code.chars()
        .map(|c| {
            if c.is_numeric() {
                '9'
            } else if c.is_ascii_uppercase() {
                'A'
            } else {
                c
            }
        })
        .collect()
}

fn fnv1a(s: &str) -> u32 {
    let mut h: u32 = 0x811C_9DC5;
    for b in s.bytes() {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

fn vector_in(features: &[String], dim: usize) -> Vec<(usize, f32)> {
    let mut counts: std::collections::BTreeMap<usize, f64> = Default::default();
    for f in features {
        *counts.entry(fnv1a(f) as usize & (dim - 1)).or_default() += 1.;
    }
    let norm = counts.values().map(|v| v * v).sum::<f64>().sqrt();
    if norm == 0. {
        return Vec::new();
    }
    counts
        .into_iter()
        .map(|(i, v)| (i, (v / norm) as f32))
        .collect()
}

fn vector(features: &[String]) -> Vec<(usize, f32)> {
    vector_in(features, DIM)
}

/// A candidate code and the model's probability that it is the OTP.
#[derive(Debug, Clone, PartialEq)]
pub struct CandidateScore {
    pub code: String,
    pub score: f32,
}

/// Finds the OTP in a message with the embedded model.
pub struct Detector {
    model: NativeModel,
    threshold: f32,
}

impl Detector {
    /// Load a `PICAOTP1` model from bytes.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, OtpError> {
        let model = NativeModel::parse(bytes)?;
        let threshold = model.threshold();
        Ok(Self { model, threshold })
    }

    /// Load the bundled SMS model (same PICAOTP1 architecture as veil-otp v1,
    /// retrained on SMS data).
    pub fn from_embedded() -> Result<Self, OtpError> {
        Self::from_bytes(include_bytes!("../assets/otp-sms-v1.bin"))
    }

    /// Load a `PICAOTP1` model from a file.
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, OtpError> {
        let bytes = std::fs::read(path.as_ref())
            .map_err(|e| OtpError::new(format!("could not read model: {e}")))?;
        Self::from_bytes(&bytes)
    }

    pub fn threshold(&self) -> f32 {
        self.threshold
    }

    /// Score every candidate in `subject` + `body`.
    pub fn scores(&self, subject: &str, body: &str) -> Vec<CandidateScore> {
        let text = Text::new(subject, body);
        text.candidates()
            .into_iter()
            .map(|(s, e)| {
                let x = vector(&text.features(subject, s, e));
                CandidateScore {
                    code: text.slice(s, e),
                    score: self.model.score(&x),
                }
            })
            .collect()
    }

    /// Score every candidate in a single text (no separate subject).
    pub fn scores_text(&self, text: &str) -> Vec<CandidateScore> {
        self.scores("", text)
    }

    /// Distinct codes above the threshold, longest first.
    pub fn codes(&self, subject: &str, body: &str) -> Vec<String> {
        let mut codes: Vec<String> = Vec::new();
        for candidate in self.scores(subject, body) {
            if candidate.score >= self.threshold && !codes.contains(&candidate.code) {
                codes.push(candidate.code);
            }
        }
        codes.sort_by_key(|c| std::cmp::Reverse(c.chars().count()));
        codes
    }

    /// The single most likely code above the threshold.
    pub fn detect(&self, text: &str) -> Option<CandidateScore> {
        self.detect_parts("", text)
    }

    /// The single most likely code above the threshold, with a separate subject.
    pub fn detect_parts(&self, subject: &str, body: &str) -> Option<CandidateScore> {
        self.scores(subject, body)
            .into_iter()
            .filter(|candidate| candidate.score >= self.threshold)
            .max_by(|a, b| a.score.total_cmp(&b.score))
    }
}

/// A code as it is typed into a form: without spaces or hyphens, without a
/// short uppercase prefix before digits (`G-123456` -> `123456`), and with
/// digits from other scripts converted to ASCII.
pub fn copyable(code: &str) -> String {
    let code = code.trim();
    let code = match code.split_once('-') {
        Some((prefix, rest))
            if (1..=3).contains(&prefix.len())
                && prefix.bytes().all(|b| b.is_ascii_uppercase())
                && rest.chars().all(|c| c.is_numeric() || c == ' ' || c == '-') =>
        {
            rest
        }
        _ => code,
    };
    code.chars()
        .filter(|&c| c != ' ' && c != '-')
        .map(ascii_digit)
        .collect()
}

fn ascii_digit(c: char) -> char {
    const ZEROS: [u32; 19] = [
        0x0660, 0x06F0, 0x07C0, 0x0966, 0x09E6, 0x0A66, 0x0AE6, 0x0B66, 0x0BE6, 0x0C66, 0x0CE6,
        0x0D66, 0x0E50, 0x0ED0, 0x0F20, 0x1040, 0x17E0, 0x1810, 0xFF10,
    ];
    let code = u32::from(c);
    ZEROS
        .iter()
        .find(|&&zero| (zero..zero + 10).contains(&code))
        .and_then(|zero| char::from_digit(code - zero, 10))
        .unwrap_or(c)
}

/// Every string in `text` shaped like a code, longest first, without the model.
pub fn candidates(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for piece in pieces(text, MAX_TEXT / 2) {
        let t = Text::new(piece, "");
        for (s, e) in t.candidates_within(usize::MAX) {
            let code = t.slice(s, e);
            if !out.contains(&code) {
                out.push(code);
            }
        }
    }
    out.sort_by_key(|c| std::cmp::Reverse(c.chars().count()));
    out
}

fn pieces(text: &str, most: usize) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while rest.chars().count() > most {
        let limit = rest.char_indices().nth(most).map_or(rest.len(), |(i, _)| i);
        let cut = rest[..limit]
            .rfind('\n')
            .or_else(|| rest[..limit].rfind(char::is_whitespace))
            .map_or(limit, |i| i + rest[i..].chars().next().map_or(1, char::len_utf8));
        out.push(&rest[..cut]);
        rest = &rest[cut..];
    }
    out.push(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detector() -> Detector {
        Detector::from_embedded().expect("embedded model")
    }

    #[test]
    fn finds_the_code_and_not_the_other_numbers() {
        let detector = detector();
        let codes = detector.codes(
            "Your Acme sign-in code",
            "Hi Sam,\n\nUse 739204 to sign in. It expires in 10 minutes.\n\nOrder #551920 is unaffected. Call 1-800-555-0199.\n© 2026 Acme, 500 Main St, Springfield, IL 62701",
        );
        assert_eq!(codes, ["739204"]);
        let none = detector.codes(
            "Your order #839201 has shipped",
            "Total: $45.10. Tracking number 9400111899223. Delivery on 2026-03-04.",
        );
        assert!(none.is_empty(), "{none:?}");
    }

    #[test]
    fn copyable_normalizes_codes() {
        assert_eq!(copyable("482913"), "482913");
        assert_eq!(copyable("482 913"), "482913");
        assert_eq!(copyable("482-913"), "482913");
        assert_eq!(copyable("G-551203"), "551203");
        assert_eq!(copyable("AB12CD"), "AB12CD");
        assert_eq!(copyable("AB-12CD"), "AB12CD");
        assert_eq!(copyable("４８２９１３"), "482913");
        assert_eq!(copyable("١٢٣ ٤٥٦"), "123456");
        assert_eq!(copyable("۸۲۵۶"), "8256");
    }
}
