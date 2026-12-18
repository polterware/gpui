//! The websocket client: one thread that reads the devserver and forwards what matters to the
//! main thread. It never touches code itself; patches are applied by the driver, between frames.

use futures::channel::mpsc::UnboundedSender;
use tungstenite::Message;

use super::log;
use super::protocol::{self, Event};

/// What the client thread reports to the main thread.
#[derive(Debug, PartialEq)]
pub(crate) enum Signal {
    Connected,
    Event(Event),
    /// The connection could not open or closed; the reason, when it was an error.
    Disconnected(Option<String>),
}

/// Starts the client thread for `uri`, reading messages meant for `pid`.
pub(crate) fn spawn(uri: String, pid: u32, tx: UnboundedSender<Signal>) {
    let spawned = std::thread::Builder::new()
        .name("gpui-hot-reload".into())
        .spawn(move || run(&uri, pid, &tx));
    if let Err(err) = spawned {
        log(format_args!("could not start the client thread: {err}"));
    }
}

pub(crate) fn run(uri: &str, pid: u32, tx: &UnboundedSender<Signal>) {
    let mut socket = match tungstenite::connect(uri) {
        Ok((socket, _response)) => socket,
        Err(err) => {
            let _ = tx.unbounded_send(Signal::Disconnected(Some(err.to_string())));
            return;
        }
    };
    if tx.unbounded_send(Signal::Connected).is_err() {
        return;
    }
    let reason = loop {
        match socket.read() {
            Ok(Message::Text(text)) => match protocol::parse(&text, pid) {
                Ok(Some(event)) => {
                    if tx.unbounded_send(Signal::Event(event)).is_err() {
                        // The app is gone.
                        return;
                    }
                }
                Ok(None) => {}
                Err(err) => log(format_args!("{err}")),
            },
            Ok(Message::Close(_)) => break None,
            Ok(_) => {}
            Err(tungstenite::Error::ConnectionClosed) => break None,
            Err(err) => break Some(err.to_string()),
        }
    };
    let _ = tx.unbounded_send(Signal::Disconnected(reason));
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt as _;
    use futures::channel::mpsc::unbounded;
    use std::net::TcpListener;

    /// A devserver on a free local port that checks the handshake, sends `frames`, and closes.
    fn devserver(frames: Vec<&'static str>) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut query = String::new();
            let mut socket = tungstenite::accept_hdr(
                stream,
                |request: &tungstenite::handshake::server::Request, response| {
                    query = request.uri().to_string();
                    Ok(response)
                },
            )
            .unwrap();
            for frame in frames {
                socket.send(Message::text(frame)).unwrap();
            }
            socket.close(None).unwrap();
            // Let the close handshake finish.
            while socket.read().is_ok() {}
            query
        });
        let uri = protocol::handshake_uri(&format!("ws://{addr}/_dioxus"), 11, 0, 42);
        (uri, server)
    }

    fn collect(uri: &str, pid: u32) -> Vec<Signal> {
        let (tx, rx) = unbounded();
        run(uri, pid, &tx);
        drop(tx);
        futures::executor::block_on(rx.collect())
    }

    #[test]
    fn forwards_events_in_order_and_reports_the_close() {
        let (uri, server) = devserver(vec![
            "\"HotPatchStart\"",
            r#"{"HotReload":{"templates":[],"jump_table":null,"for_pid":42}}"#,
            "not json",
            "\"Shutdown\"",
        ]);
        let signals = collect(&uri, 42);
        assert_eq!(
            signals,
            vec![
                Signal::Connected,
                Signal::Event(Event::PatchStarted),
                Signal::Event(Event::Shutdown),
                Signal::Disconnected(None),
            ]
        );
        let query = server.join().unwrap();
        assert!(
            query.contains("aslr_reference=11&build_id=0&pid=42"),
            "{query}"
        );
    }

    #[test]
    fn a_missing_devserver_is_a_disconnect_with_a_reason() {
        // Bind and drop, so the port is free and nothing listens there.
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let signals = collect(&format!("ws://127.0.0.1:{port}/_dioxus"), 1);
        assert!(
            matches!(signals.as_slice(), [Signal::Disconnected(Some(_))]),
            "{signals:?}"
        );
    }
}
