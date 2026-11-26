use mergelint_adapter_jev::Jev;
use mergelint_model::{Likelihood, Question, RuleId};
use mergelint_ports::Oracle;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::thread::{self, JoinHandle};
use std::time::Duration;

struct Heard {
    head: String,
    body: Value,
}

fn stand_in(status: &str, reply: &str) -> (String, JoinHandle<Heard>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1/systemone", listener.local_addr().unwrap());
    let reply = format!(
        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
        reply.len()
    );
    let heard = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut head = String::new();
        let mut length = 0;
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            if line == "\r\n" {
                break;
            }
            let line = line.to_ascii_lowercase();
            if let Some(value) = line.strip_prefix("content-length:") {
                length = value.trim().parse().unwrap();
            }
            head.push_str(&line);
        }
        let mut sent = vec![0; length];
        reader.read_exact(&mut sent).unwrap();
        stream.write_all(reply.as_bytes()).unwrap();
        Heard {
            head,
            body: serde_json::from_slice(&sent).unwrap(),
        }
    });
    (url, heard)
}

fn question() -> Question {
    Question {
        rule: RuleId::parse("sample/kind").unwrap(),
        ask: "Is this text kind?".to_owned(),
        state: "Thank you for the careful review.".to_owned(),
    }
}

fn jev(url: &str) -> Jev {
    Jev::new(url, "jev-1.14.0", "secret-key", Duration::from_secs(10))
}

#[test]
fn a_question_is_sent_as_one_noul_and_its_probability_comes_back() {
    let reply = json!({
        "model": "jev-1.14.0",
        "answers": { "answer": { "type": "noul", "noul": 0.98 } },
        "usage": { "input_tokens": 120, "output_tokens": 12 }
    });
    let (url, heard) = stand_in("200 OK", &reply.to_string());
    let likelihood = jev(&url).likelihood(&question()).unwrap();
    assert_eq!(likelihood, Likelihood::from_probability(0.98).unwrap());
    let heard = heard.join().unwrap();
    assert!(heard.head.starts_with("post /v1/systemone http/1.1\r\n"));
    assert!(heard.head.contains("authorization: bearer secret-key\r\n"));
    assert!(heard.head.contains("content-type: application/json"));
    assert_eq!(
        heard.body,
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
    let (url, heard) = stand_in("401 Unauthorized", "{\"detail\":\"bad key\"}");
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
        let (url, heard) = stand_in("200 OK", &reply.to_string());
        assert!(jev(&url).likelihood(&question()).is_err());
        heard.join().unwrap();
    }
}

#[test]
fn the_key_is_not_in_what_debugging_prints() {
    let shown = format!("{:?}", jev("http://127.0.0.1:9/v1/systemone"));
    assert!(!shown.contains("secret-key"), "{shown}");
}
