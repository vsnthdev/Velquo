//! Small standalone stub that imports only the isolated OTP detection crate.
//!
//! Usage:
//!   cargo run --release --bin otp_stub
//!   cargo run --release --bin otp_stub -- "Your OTP is 123456"
//!
//! With no arguments it runs the exact AMEX example and a deterministic
//! synthetic suite of SMS messages.

use otp_detector::{copyable, Detector};
use std::process::ExitCode;

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.next() % (hi - lo + 1)
    }

    fn pick<'a>(&mut self, values: &[&'a str]) -> &'a str {
        values[(self.next() as usize) % values.len()]
    }
}

const SERVICES: &[&str] = &[
    "AMEX", "HDFC Bank", "ICICI Bank", "SBI", "Paytm", "Amazon", "Google", "Microsoft",
    "WhatsApp", "PhonePe", "Razorpay", "Flipkart", "Netflix", "Uber", "Zomato", "IRCTC",
    "Myntra", "Swiggy", "Airtel", "Jio",
];

const MERCHANTS: &[&str] = &[
    "ABCOM Priv",
    "Amazon India",
    "Flipkart",
    "Swiggy",
    "Uber",
    "Reliance Digital",
    "Croma",
    "IRCTC",
    "Zomato",
    "Myntra",
];

const PHONES: &[&str] = &["1-800-555-0199", "022-1234-5678", "18001234567"];
const DATES: &[&str] = &["2026-03-04", "04-03-2026", "2026/03/04"];
const TIMES: &[&str] = &["10:30", "22:45", "18:05"];

fn digits(rng: &mut Rng, len: usize) -> String {
    let mut s = String::with_capacity(len);
    for _ in 0..len {
        s.push((b'0' + rng.range(0, 9) as u8) as char);
    }
    s
}

fn make_otp(rng: &mut Rng) -> String {
    // Mostly 6 digits, but cover 4, 5, 7, 8 digit codes too.
    let len = match rng.range(0, 9) {
        0 => 4,
        1 => 5,
        2 | 3 | 4 | 5 | 6 => 6,
        7 => 7,
        _ => 8,
    };
    let mut otp = digits(rng, len);
    // Avoid a trivially pathological all-same-digit code.
    if otp.chars().all(|c| c == otp.chars().next().unwrap()) {
        otp.replace_range(0..1, "1");
    }
    otp
}

fn styled_code(rng: &mut Rng, otp: &str) -> String {
    if otp.len() == 6 {
        match rng.range(0, 19) {
            0 => format!("{} {}", &otp[..3], &otp[3..]),
            1 => format!("{}-{}", &otp[..3], &otp[3..]),
            2 => format!("G-{otp}"),
            _ => otp.to_string(),
        }
    } else {
        otp.to_string()
    }
}

fn make_message(rng: &mut Rng) -> (String, String) {
    let service = rng.pick(SERVICES);
    let merchant = rng.pick(MERCHANTS);
    let phone = rng.pick(PHONES);
    let date = rng.pick(DATES);
    let time = rng.pick(TIMES);
    let otp = make_otp(rng);
    let code = styled_code(rng, &otp);

    // Distractors that must NOT win: amounts, card endings, order IDs.
    let mut amount;
    loop {
        amount = format!("{}.{:02}", rng.range(100, 25_000), rng.range(0, 99));
        if !amount.contains(&otp) {
            break;
        }
    }
    let mut last4;
    loop {
        last4 = digits(rng, 4);
        if last4 != otp && !otp.ends_with(&last4) && !otp.starts_with(&last4) {
            break;
        }
    }
    let order = rng.range(100_000, 99_999_999).to_string();

    let template = rng.range(0, 24);
    let subject = match rng.range(0, 3) {
        0 => String::new(),
        1 => format!("{service} verification"),
        _ => format!("{service} OTP"),
    };
    let body = match template {
        0 => format!("{service}: {code} is your verification code. Do not share it with anyone."),
        1 => format!("Your {service} verification code is {code}. It expires in 10 minutes."),
        2 => format!("Use {code} to verify your {service} account. Order #{order} is unaffected."),
        3 => format!("{service} verification code to authorize a purchase of INR {amount} at {merchant} for Card ending with {last4} is mentioned below. Do not disclose it with anyone. OTP: {code}"),
        4 => format!("Dear Customer, INR {amount} debited from card ending {last4} at {merchant}. OTP to authorise: {code}. Never share OTP."),
        5 => format!("OTP for transaction of INR {amount} at {merchant} is {code}. Card ending {last4}. Valid 10 mins."),
        6 => format!("Your OTP is {code} for login to {service}. Ref #{order}. Call {phone} for help."),
        7 => format!("{service} login code: {code}. Sent on {date}. Order #{order}."),
        8 => format!("Payment of INR {amount} at {merchant} needs approval. Card ending {last4}. Your OTP is {code}."),
        9 => format!("{code} is your {service} one-time password. Total: ₹{amount}. ZIP 94043."),
        10 => format!("Authentication code for {service}: {code} (valid for 5 minutes). Booking ID {order} on {date}."),
        11 => format!("Your {service} code is {code}. If you didn't request it, ignore this message. Ref {order}."),
        12 => format!("Do not share this code with anyone. {code} is your {service} OTP for completing the purchase of INR {amount}."),
        13 => format!("Amount: ${amount}. Merchant: {merchant}. Card: ****{last4}. Verification code: {code}."),
        14 => format!("Your one-time password for {service} is {code}. It is valid until {time}. Order ID: {order}."),
        15 => format!("Transaction of INR {amount} at {merchant} on card ending {last4}. Enter OTP {code} to confirm."),
        16 => format!("Your {service} OTP is {code} for order #{order}. Do not share it."),
        17 => format!("{service}: OTP {code} for amount INR {amount}. Ref {order}. Card ending {last4}."),
        18 => format!("Login attempt detected on {service}. Enter verification code {code} to continue. Date: {date}."),
        19 => format!("Your 6-digit {service} verification code is {code}. This code expires in 5 minutes. Contact {phone}."),
        20 => format!("Here is your code: {code}. It is for {service} sign in. Amount ₹{amount}. Order {order}."),
        21 => format!("Your OTP to authorize INR {amount} at {merchant} for card ending {last4} is mentioned below. OTP: {code}"),
        22 => format!("{service} security alert: a login was requested on {date} at {time}. Your verification code is {code}. Ref: {order}."),
        23 => format!("Your OTP for {service} is {code}. Valid for 5 minutes. Do not share this OTP with anyone."),
        _ => format!("INR {amount} spent on card ending {last4} at {merchant}. Not you? Call {phone}. Your {service} OTP for verification is {code}."),
    };
    let body = if subject.is_empty() {
        body
    } else {
        format!("{subject}\n{body}")
    };
    (body, otp)
}

fn run_synthetic(detector: &Detector) -> (usize, usize, Vec<String>) {
    const COUNT: usize = 500;
    let mut rng = Rng::new(0x9E37_79B9_7F4A_7C15);
    let mut correct = 0usize;
    let mut failures = Vec::new();
    for i in 0..COUNT {
        let (message, expected) = make_message(&mut rng);
        let found = detector.detect(&message).map(|c| copyable(&c.code));
        if found.as_deref() == Some(expected.as_str()) {
            correct += 1;
        } else if failures.len() < 12 {
            failures.push(format!(
                "#{i}: expected {expected}, got {found:?}\n    {}",
                message.replace('\n', " | ")
            ));
        }
    }
    (correct, COUNT, failures)
}

fn main() -> ExitCode {
    let detector = match Detector::from_embedded() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("failed to load embedded model: {e}");
            return ExitCode::FAILURE;
        }
    };

    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        let text = args.join(" ");
        let scores = detector.scores_text(&text);
        for c in &scores {
            println!("candidate {:<12} score {:.6}", c.code, c.score);
        }
        match detector.detect(&text) {
            Some(best) => println!("detected: {} (copyable: {})", best.code, copyable(&best.code)),
            None => println!("detected: none"),
        }
        return ExitCode::SUCCESS;
    }

    println!("== Exact AMEX example ==");
    let amex = "AMEX verification code to authorize a purchase of INR 6195.00 at ABCOM Priv for Card ending with 1004 is mentioned below. Do not disclose it with anyone. OTP: 157844";
    for c in detector.scores_text(amex) {
        println!("candidate {:<12} score {:.6}", c.code, c.score);
    }
    let amex_found = detector.detect(amex).map(|c| copyable(&c.code));
    println!("detected: {:?} (expected: Some(\"157844\"))", amex_found);
    let amex_ok = amex_found.as_deref() == Some("157844");

    println!("\n== Synthetic OTP suite ==");
    let (correct, total, failures) = run_synthetic(&detector);
    println!(
        "exactly correct: {correct}/{total} ({:.2}%)",
        correct as f64 / total as f64 * 100.
    );
    for failure in &failures {
        println!("FAIL {failure}");
    }

    if amex_ok && correct >= total {
        println!("\nALL CHECKS PASSED");
        ExitCode::SUCCESS
    } else {
        println!("\nSOME CHECKS FAILED");
        ExitCode::FAILURE
    }
}
