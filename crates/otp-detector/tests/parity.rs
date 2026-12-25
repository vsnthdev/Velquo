use otp_detector::Detector;

/// End-to-end parity against the reference implementation's fixtures:
/// candidate finding, feature hashing, vector normalization and model scores
/// must all produce the same results as the training code.
#[test]
fn matches_reference_parity_fixtures() {
    let raw = include_str!("parity.json");
    let cases: serde_json::Value = serde_json::from_str(raw).expect("parity json");
    // Parity fixtures belong to the original upstream v1 model.
    let model_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/otp-v1.bin");
    let detector = Detector::from_file(model_path).expect("reference model");

    for case in cases.as_array().expect("array") {
        let subject = case["subject"].as_str().unwrap();
        let body = case["body"].as_str().unwrap();
        let got = detector.scores(subject, body);
        let want = case["candidates"].as_array().unwrap();
        assert_eq!(got.len(), want.len(), "candidate count for {subject:?}");
        for (got, want) in got.iter().zip(want) {
            let code = want["code"].as_str().unwrap();
            assert_eq!(got.code, code, "code for {subject:?}");
            let expected = want["score"].as_f64().unwrap() as f32;
            assert!(
                (got.score - expected).abs() < 1e-4,
                "{code:?}: got {} expected {expected}",
                got.score
            );
        }
    }
}
