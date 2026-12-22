//! Local HTTP server for tests: replays canned responses and records requests.

use reqwest::blocking::Client;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::LazyLock;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

pub struct MockServer {
    url: String,
    requests: Receiver<String>,
}

impl MockServer {
    /// Answers the n-th request with the n-th `(status line, body)`, then stops listening.
    pub fn start(responses: &[(&str, &str)]) -> Self {
        Self::start_raw(
            responses
                .iter()
                .map(|(status, body)| http_response(status, body.len(), body))
                .collect(),
        )
    }

    /// Same as [`Self::start`], but takes complete HTTP responses, including invalid ones.
    pub fn start_raw(responses: Vec<String>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (sender, requests) = channel();
        std::thread::spawn(move || {
            for response in responses {
                let (mut stream, _) = listener.accept().unwrap();
                // Recorded before answering, so the client never outruns `requests`.
                let _ = sender.send(read_head(&stream));
                let _ = stream.write_all(response.as_bytes());
            }
        });
        Self { url, requests }
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    /// Heads (request line and headers) of the requests received since the last call.
    pub fn requests(&self) -> Vec<String> {
        self.requests.try_iter().collect()
    }
}

pub fn http_response(status: &str, content_length: usize, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Length: {content_length}\r\nConnection: close\r\n\r\n{body}"
    )
}

/// Client that ignores proxy settings of the environment. Shared, because building one is slow.
pub fn local_client() -> Client {
    static CLIENT: LazyLock<Client> = LazyLock::new(|| {
        Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap()
    });
    CLIENT.clone()
}

fn read_head(stream: &TcpStream) -> String {
    BufReader::new(stream)
        .lines()
        .map_while(Result::ok)
        .take_while(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}
