use mergelint_fakes::http;
use std::io::{Read, Write};
use std::net::TcpStream;

fn called(url: &str, body: &str) -> String {
    let mut stream = TcpStream::connect(url.trim_start_matches("http://")).unwrap();
    write!(
        stream,
        "POST /v1 HTTP/1.1\r\nhost: here\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

#[test]
fn a_server_given_more_replies_than_it_is_called_for_stops_when_the_test_joins_it() {
    let (url, listening) = http(vec![
        ("200 OK", "{\"first\":true}".to_owned()),
        ("200 OK", "{\"second\":true}".to_owned()),
    ])
    .unwrap();
    let answer = called(&url, "asked");
    assert!(answer.ends_with("{\"first\":true}"), "{answer}");
    let heard = listening.join().unwrap();
    assert_eq!(heard.len(), 1);
    assert_eq!(heard[0].body, "asked");
}
