mod common;
use claw_weight_space::referee::{
    RefereeCase, RefereeOutcome, Verdict, capture_input, grade, load_cases, parse_answer,
};
use std::fs;

fn case(id: &str, expected: Verdict, step: Option<u32>) -> RefereeCase {
    RefereeCase {
        id: id.into(),
        group: "proof-a".into(),
        prompt: format!("Judge proof {id}"),
        expected,
        step,
    }
}

#[test]
fn answers_are_read_after_thinking_only() {
    use Verdict::*;
    assert_eq!(
        parse_answer(
            "hmm</think>**VERDICT:** INCORRECT\n**FIRST WRONG STEP:** Step 3\nREASON: sign",
            true
        ),
        (Some(Incorrect), Some(3))
    );
    assert_eq!(
        parse_answer("</think>VERDICT: CORRECT\nFIRST WRONG STEP: none", true),
        (Some(Correct), None)
    );
    assert_eq!(
        parse_answer("VERDICT: INCORRECT still thinking", true),
        (None, None)
    );
    assert_eq!(
        parse_answer(
            "VERDICT: INCORRECT</think>VERDICT: CORRECT\nFIRST WRONG STEP: none",
            true
        ),
        (Some(Correct), None)
    );
    assert_eq!(
        parse_answer("verdict: incorrect\nfirst wrong step: `12`", false),
        (Some(Incorrect), Some(12))
    );
}

#[test]
fn grading_separates_flagged_located_and_false_alarm() {
    use Verdict::*;
    let mutant = case("m", Incorrect, Some(4));
    assert_eq!(grade(&mutant, Some(Incorrect), Some(4)), (true, true, true));
    assert_eq!(
        grade(&mutant, Some(Incorrect), Some(2)),
        (true, false, false)
    );
    assert_eq!(grade(&mutant, Some(Correct), None), (false, false, false));
    let original = case("o", Correct, None);
    assert_eq!(grade(&original, Some(Correct), None), (false, false, true));
    assert_eq!(
        grade(&original, Some(Incorrect), Some(1)),
        (true, false, false)
    );
    assert_eq!(grade(&original, None, None), (false, false, false));
}

#[test]
fn case_files_are_validated() {
    let t = common::tempdir();
    let write = |name: &str, cases: &[RefereeCase]| {
        let p = t.path().join(name);
        fs::write(&p, serde_json::to_vec(cases).unwrap()).unwrap();
        p
    };
    let good = [
        case("o", Verdict::Correct, None),
        case("m", Verdict::Incorrect, Some(2)),
    ];
    assert_eq!(load_cases(&write("good.json", &good)).unwrap().len(), 2);
    assert!(load_cases(&write("a.json", &[case("m", Verdict::Incorrect, None)])).is_err());
    assert!(load_cases(&write("b.json", &[case("o", Verdict::Correct, Some(1))])).is_err());
    assert!(load_cases(&write("c.json", &[case("x#1", Verdict::Correct, None)])).is_err());
    assert!(
        load_cases(&write(
            "d.json",
            &[
                case("o", Verdict::Correct, None),
                case("o", Verdict::Correct, None)
            ]
        ))
        .is_err()
    );
}

#[test]
fn capture_input_keeps_only_the_reasoning_span() {
    let t = common::tempdir();
    let run = t.path().join("run");
    fs::create_dir(&run).unwrap();
    let cases = [case("o", Verdict::Correct, None)];
    fs::write(run.join("cases.json"), serde_json::to_vec(&cases).unwrap()).unwrap();
    let settings = serde_json::json!({"arm":"discovery","max_tokens":1024,"samples":2,"seed":1,"case_sha256":"x","input_case_file_sha256":"x","model_sha256":"x","tool_sha256":"x","prompt_suffix":"","think_end_token":99,"server":{"image":"i","gpu":"0","port":9,"context":2048},"protocol":"p"});
    fs::write(run.join("settings.json"), settings.to_string()).unwrap();
    let outcome = |sample: usize, generated: Vec<u32>, reasoning: usize, error: Option<String>| {
        RefereeOutcome {
            id: format!("o#{sample}"),
            case_id: "o".into(),
            sample,
            prompt_tokens: vec![1, 2, 3],
            generated_tokens: generated,
            reasoning_tokens: reasoning,
            error,
            ..Default::default()
        }
    };
    let lines = [
        outcome(0, vec![10, 11, 99, 12], 2, None),
        outcome(1, vec![10], 1, Some("backend failed".into())),
    ];
    let text: String = lines
        .iter()
        .map(|o| serde_json::to_string(o).unwrap() + "\n")
        .collect();
    fs::write(run.join("results.jsonl"), text).unwrap();
    let (bin, records) = (t.path().join("in.bin"), t.path().join("records.json"));
    let summary = capture_input(&[run.as_path()], &bin, &records).unwrap();
    assert_eq!(summary["records"], 1);
    let b = fs::read(&bin).unwrap();
    let u32_at = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    assert_eq!(&b[..4], b"WSPI");
    assert_eq!((u32_at(4), u32_at(8)), (1, 1));
    let id_len = u32_at(12) as usize;
    assert_eq!(&b[16..16 + id_len], b"discovery:o#0");
    let p = 16 + id_len;
    assert_eq!((u32_at(p), u32_at(p + 4)), (3, 2));
    let tokens: Vec<u32> = (0..5).map(|k| u32_at(p + 8 + 4 * k)).collect();
    assert_eq!(tokens, [1, 2, 3, 10, 11]);
    assert_eq!(b.len(), p + 8 + 20);
}
