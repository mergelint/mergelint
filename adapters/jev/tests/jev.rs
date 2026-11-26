use mergelint_adapter_jev::Jev;
use mergelint_fakes::http;
use mergelint_model::{Likelihood, Question, RuleId};
use mergelint_ports::Oracle;
use serde_json::{Value, json};
use std::time::Duration;

fn question() -> Question {
    Question {
        rule: RuleId::parse("sample/kind").unwrap(),
        ask: "Is this text kind?".to_owned(),
        state: "Thank you for the careful review.".to_owned(),
    }
}

fn jev(url: &str) -> Jev {
    Jev::new(
        &format!("{url}/v1/systemone"),
        "jev-1.14.0",
        "secret-key",
        Duration::from_secs(10),
    )
}

#[test]
fn a_question_is_sent_as_one_noul_and_its_probability_comes_back() {
    let reply = json!({
        "model": "jev-1.14.0",
        "answers": { "answer": { "type": "noul", "noul": 0.98 } },
        "usage": { "input_tokens": 120, "output_tokens": 12 }
    });
    let (url, heard) = http(vec![("200 OK", reply.to_string())]).unwrap();
    let likelihood = jev(&url).likelihood(&question()).unwrap();
    assert_eq!(likelihood, Likelihood::from_probability(0.98).unwrap());
    let heard = heard.join().unwrap();
    assert!(heard[0].head.starts_with("post /v1/systemone http/1.1\r\n"));
    assert!(
        heard[0]
            .head
            .contains("authorization: bearer secret-key\r\n")
    );
    assert!(heard[0].head.contains("content-type: application/json"));
    let sent: Value = serde_json::from_str(&heard[0].body).unwrap();
    assert_eq!(
        sent,
        json!({
            "model": "jev-1.14.0",
            "state": "Thank you for the careful review.",
            "questions": {
                "answer": { "type": "noul", "instructions": "Is this text kind?" }
            }
        })
    );
}

#[test]
fn a_refusal_is_an_error_that_names_its_status() {
    let (url, heard) = http(vec![(
        "401 Unauthorized",
        json!({ "detail": "bad key" }).to_string(),
    )])
    .unwrap();
    let error = jev(&url).likelihood(&question()).unwrap_err();
    assert!(error.0.contains("401"), "{error}");
    heard.join().unwrap();
}

#[test]
fn a_reply_without_the_probability_is_an_error() {
    for reply in [
        json!({ "answers": {} }),
        json!({ "answers": { "answer": { "type": "noul", "noul": 1.5 } } }),
    ] {
        let (url, heard) = http(vec![("200 OK", reply.to_string())]).unwrap();
        assert!(jev(&url).likelihood(&question()).is_err());
        heard.join().unwrap();
    }
}

#[test]
fn the_key_is_not_in_what_debugging_prints() {
    let shown = format!("{:?}", jev("http://127.0.0.1:9"));
    assert!(!shown.contains("secret-key"), "{shown}");
}
