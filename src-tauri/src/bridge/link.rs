//! The bridge's local pipe: a named pipe on Windows, a Unix socket elsewhere, open only to this user.

use std::io;

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub use unix::{Listener, Peer, Stream, connect, finish, hears, name_for};
#[cfg(windows)]
pub use windows::{Listener, Peer, Stream, connect, finish, hears, name_for};

/// From the OS generator, since tab tokens and pipe names must not be guessable.
pub fn random_hex(bytes: usize) -> io::Result<String> {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).map_err(io::Error::other)?;
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}

/// A new address no other launch has used.
pub fn new_name() -> io::Result<String> {
    Ok(name_for(&random_hex(16)?))
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn a_client_line_reaches_the_listener_and_the_answer_comes_back() {
        let name = new_name().unwrap();
        let mut listener = Listener::bind(&name).unwrap();
        let server = thread::spawn(move || {
            let stream = listener.accept().unwrap().unwrap();
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            let mut out = &stream;
            out.write_all(line.to_uppercase().as_bytes()).unwrap();
            finish(&stream).unwrap();
        });

        let mut client = connect(&name).unwrap().unwrap();
        client.write_all(b"hello\n").unwrap();
        let mut answer = String::new();
        client.read_to_string(&mut answer).unwrap();
        server.join().unwrap();

        assert_eq!(answer, "HELLO\n");
    }

    #[test]
    fn a_word_is_heard_in_time_and_a_silent_or_closed_end_is_not_waited_for() {
        let name = new_name().unwrap();
        let mut listener = Listener::bind(&name).unwrap();
        let mut heard = |says: &str, closes: bool, wait: Duration| {
            let mut client = connect(&name).unwrap().unwrap();
            let stream = listener.accept().unwrap().unwrap();
            client.write_all(says.as_bytes()).unwrap();
            let kept = (!closes).then_some(client);
            let began = Instant::now();
            let heard = hears(&stream, "took\n", wait);
            drop(kept);
            (heard, began.elapsed())
        };
        let (long, short) = (Duration::from_secs(20), Duration::from_millis(200));

        // One that says it and ends at once, as a hook's helper does.
        assert!(heard("took\n", true, long).0);
        assert!(heard("took\n", false, long).0);
        assert!(!heard("nope\n", false, long).0);
        let (word, took) = heard("", true, long);
        assert!(!word && took < long);
        let (word, took) = heard("to", false, short);
        assert!(!word && took >= short && took < long);
    }

    #[test]
    fn who_watches_a_request_leaves_the_word_after_the_answer_unread() {
        let name = new_name().unwrap();
        let mut listener = Listener::bind(&name).unwrap();
        for answered in [true, false] {
            let mut client = connect(&name).unwrap().unwrap();
            let stream = listener.accept().unwrap().unwrap();
            let needed = Arc::new(AtomicBool::new(true));
            let (peer, still) = (Peer::of(&stream).unwrap(), Arc::clone(&needed));
            let watcher = thread::spawn(move || peer.gone_while(|| still.load(Ordering::SeqCst)));
            if answered {
                needed.store(false, Ordering::SeqCst);
                client.write_all(b"took\n").unwrap();
                assert!(hears(&stream, "took\n", Duration::from_secs(20)));
            }
            drop(client);
            // A pipe is watched by its program, which here is the test itself.
            if cfg!(windows) {
                needed.store(false, Ordering::SeqCst);
            }
            watcher.join().unwrap();
        }
    }

    #[test]
    fn nobody_listening_is_none() {
        assert!(connect(&new_name().unwrap()).unwrap().is_none());
    }

    #[test]
    fn names_differ_on_each_call() {
        assert_ne!(new_name().unwrap(), new_name().unwrap());
        assert_eq!(random_hex(16).unwrap().len(), 32);
    }
}
