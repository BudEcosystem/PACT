//! P24: a voice agent says how a call goes — what it says first
//! (`opens-with:`), how it sounds (`speaking-style:`, `speaks-at:`), which line
//! of its answer is spoken (`speaks-field:`), when silence ends the call
//! (`hangs-up-after:`), how long a call may last (`calls-last-at-most:`), and
//! the rest in the speaking runtime's own words (`settings:`). `hears-with:`
//! and `speaks-with:` may be written `{id, alias}`, and are held exactly as the
//! id alone is: to the model's kind, its voices and `allow-egress:`.
//!
//! Each case runs the real binary over files on disk.

use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

const CATALOGUE: &str = "models:\n  \
    whisper-large-v3:\n    kind: transcription\n    served-by: [{runtime: vllm, endpoint: local}]\n    \
    capabilities: {modality-in: [audio], modality-out: [text], languages: [en]}\n  \
    kokoro-82m:\n    kind: speech\n    served-by: [{runtime: vllm, endpoint: local}]\n    \
    capabilities: {modality-in: [text], modality-out: [audio], languages: [en], voices: [af_heart, bm_george]}\n  \
    cloud-stt:\n    kind: transcription\n    served-by: [{runtime: openai-api}]\n  \
    local-desk:\n    family: local-desk\n    served-by: [{runtime: vllm, endpoint: local}]\n";

const VOICE: &str = "voice:\n  pipeline: transcribe-think-speak\n  \
    hears-with: {id: whisper-large-v3, alias: prod-stt}\n  \
    speaks-with: {id: kokoro-82m, alias: prod-tts}\n  speaks-as: af_heart\n  speaks-at: 1.1\n  \
    opens-with: Hello, you are through to {{run-inputs.shop-name}}.\n  \
    speaking-style: warm and unhurried; never reads a web address out\n  \
    speaks-field: reply\n  hangs-up-after: 30s\n  calls-last-at-most: 15 minutes\n  \
    settings:\n    noise-cancellation: strong\n";

/// A workspace under `allow-egress: []` whose agent `desk` answers in words,
/// is sent a recording, and writes `voice`.
fn tree(voice: &str, answers: &str) -> PathBuf {
    let dst = std::env::temp_dir().join(format!(
        "pact-voice-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dst);
    for dir in ["agents/desk", "models"] {
        std::fs::create_dir_all(dst.join(dir)).unwrap();
    }
    std::fs::write(
        dst.join("workspace.yaml"),
        "name: v\ndescription: A phone desk.\nallow-egress: []\n",
    )
    .unwrap();
    std::fs::write(dst.join("models/catalog.yaml"), CATALOGUE).unwrap();
    std::fs::write(
        dst.join("agents/desk/agent.yaml"),
        format!(
            "description: Answers the phone.\ninstructions: Answer briefly.\nmodel: local-desk\n\
             run-inputs:\n  shop-name: text\n{answers}{voice}"
        ),
    )
    .unwrap();
    dst
}

const HEARD: &str = "accepts:\n  message: audio\nanswers-with:\n  reply: text\n  ticket: text\n";

fn said(voice: &str, answers: &str) -> (i32, Vec<(String, String)>) {
    let dst = tree(voice, answers);
    let out = Command::new(env!("CARGO_BIN_EXE_pact"))
        .args(["check", "--json", dst.to_str().unwrap()])
        .output()
        .expect("runs");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let _ = std::fs::remove_dir_all(&dst);
    (
        out.status.code().unwrap_or(-1),
        report["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|d| d["severity"] != "note")
            .map(|d| {
                (
                    d["rule"].as_str().unwrap().to_string(),
                    d["severity"].as_str().unwrap().to_string(),
                )
            })
            .collect(),
    )
}

fn rules(voice: &str, answers: &str) -> Vec<String> {
    said(voice, answers).1.into_iter().map(|(r, _)| r).collect()
}

#[test]
fn a_call_written_out_loads_and_keeps_each_model_as_written() {
    assert_eq!(said(VOICE, HEARD), (0, vec![]));
    let dst = tree(VOICE, HEARD);
    let out = Command::new(env!("CARGO_BIN_EXE_pact"))
        .args(["show", dst.to_str().unwrap()])
        .output()
        .expect("runs");
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    let voice = &doc["agents"]["desk"]["voice"];
    assert_eq!(
        voice["hears-with"],
        serde_json::json!({"id": "whisper-large-v3", "alias": "prod-stt"})
    );
    assert_eq!(voice["speaks-field"], "reply");
    assert_eq!(voice["settings"]["noise-cancellation"], "strong");
    let _ = std::fs::remove_dir_all(&dst);
}

#[test]
fn a_model_written_long_is_held_as_the_id_alone_is() {
    assert_eq!(
        rules(
            &VOICE.replace("speaks-as: af_heart", "speaks-as: am_adam"),
            HEARD
        ),
        vec!["loader/a-voice-the-speaker-does-not-have"],
        "the voices are the long entry's `id:`'s"
    );
    for written in ["{id: cloud-stt, alias: hosted}", "cloud-stt"] {
        let voice = VOICE.replace("{id: whisper-large-v3, alias: prod-stt}", written);
        assert_eq!(
            rules(&voice, HEARD),
            vec!["loader/leaves-the-box"],
            "{written}"
        );
    }
    let wrong_kind = VOICE.replace(
        "{id: whisper-large-v3, alias: prod-stt}",
        "{id: kokoro-82m, alias: wrong}",
    );
    assert_eq!(
        rules(&wrong_kind, HEARD),
        vec!["loader/the-wrong-kind-of-model"],
        "a speaker cannot hear"
    );
}

#[test]
fn the_line_it_speaks_is_one_it_answers_with() {
    assert_eq!(
        rules(
            &VOICE.replace("speaks-field: reply", "speaks-field: summary"),
            HEARD
        ),
        vec!["loader/speaks-a-line-it-does-not-answer-with"]
    );
    assert_eq!(
        said(
            &VOICE.replace("speaks-field: reply", "speaks-field: ticket"),
            HEARD
        ),
        (0, vec![])
    );
}

#[test]
fn a_cascade_hears_and_speaks_for_an_agent_that_answers_in_words() {
    let words = "answers-with:\n  reply: text\n";
    assert_eq!(said(VOICE, words), (0, vec![]));
    let one_model = "voice:\n  pipeline: one-speech-model\n";
    assert_eq!(
        said(one_model, words).1,
        vec![(
            "loader/a-voice-nobody-hears".to_string(),
            "warning".to_string()
        )]
    );
}

#[test]
fn what_it_says_first_is_filled_like_its_instructions() {
    let voice = VOICE.replace("{{run-inputs.shop-name}}", "{{run-inputs.shop}}");
    assert_eq!(rules(&voice, HEARD), vec!["loader/no-such-run-input"]);
}
