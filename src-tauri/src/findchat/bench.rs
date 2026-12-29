//! Made-up chats of the size a busy account has, and what a search over them costs. Run by hand, in a release build.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use crate::findchat::{Batch, ChatFinder, Places, Source};

const MB: u64 = 1024 * 1024;

/// Numbers that look random and are the same each time.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 >> 11).unwrap() % below
    }

    fn pick<'a, T: ?Sized>(&mut self, all: &[&'a T]) -> &'a T {
        all[self.roll(all.len())]
    }
}

const WORDS: &[&str] = &[
    "the", "of", "and", "to", "in", "is", "that", "for", "it", "with", "this", "file", "line",
    "function", "return", "string", "number", "error", "warning", "module", "import", "export",
    "const", "session", "account", "terminal", "window", "button", "state", "render", "update",
    "version", "release", "branch", "commit", "review", "change", "folder", "project", "service",
    "output", "input", "message", "request", "response", "server", "client", "token", "address",
    "search", "result", "memory", "thread", "process", "handle", "buffer", "length", "index",
    "value", "option", "config", "default", "install", "package", "build", "compile", "check",
    "should", "would", "because", "before", "after", "while", "there", "their", "which", "about",
];

fn sentence(dice: &mut Dice, words: usize) -> String {
    let words: Vec<&str> = (0..words).map(|_| dice.pick(WORDS)).collect();
    words.join(" ")
}

/// A tool's result as it stands in a record: escaped lines of code, paths, and now and then a blob.
fn tool_result(dice: &mut Dice, size: usize) -> String {
    const HEX: &[u8] = b"0123456789abcdefABCDEFGHIJKLMNOPQRSTUVWXYZghijklmnopqrstuvwxyz+/";
    let mut out = String::with_capacity(size + 200);
    while out.len() < size {
        match dice.roll(12) {
            0 => out.extend((0..160).map(|_| char::from(HEX[dice.roll(HEX.len())]))),
            1 => out.push_str(r"C:\\Users\\someone\\code\\app\\src\\"),
            _ => out.push_str(&format!("{:>5}\\t    ", dice.roll(90_000))),
        }
        let words = 6 + dice.roll(8);
        out.push_str(&sentence(dice, words));
        out.push_str("();\\n");
    }
    out
}

/// One chat of about `size` bytes, with `said` in one of its messages.
fn write_chat(path: &Path, cwd: &str, size: u64, said: Option<&str>, dice: &mut Dice) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut out = BufWriter::with_capacity(1 << 20, File::create(path).unwrap());
    let cwd = cwd.replace('\\', r"\\");
    let mut written = 0;
    let mut n = 0u64;
    let mut put = |line: String| {
        written += line.len() as u64 + 1;
        writeln!(out, "{line}").unwrap();
        written
    };
    let mut at = 0;
    let mut still = said;
    while at < size {
        n += 1;
        let time = format!(
            "2026-12-{:02}T{:02}:{:02}:00.000Z",
            1 + n / 1440 % 28,
            n / 60 % 24,
            n % 60
        );
        let words = 5 + dice.roll(40);
        let mut text = sentence(dice, words);
        if at > size / 2
            && let Some(said) = still.take()
        {
            text = format!("{text} {said} {text}");
        }
        at = match dice.roll(4) {
            0 => put(format!(
                r#"{{"type":"user","cwd":"{cwd}","timestamp":"{time}","message":{{"role":"user","content":"{text}"}}}}"#
            )),
            1 => put(format!(
                r#"{{"type":"assistant","cwd":"{cwd}","timestamp":"{time}","message":{{"role":"assistant","content":[{{"type":"text","text":"{text}"}},{{"type":"tool_use","name":"Bash","input":{{"command":"{text}"}}}}]}}}}"#
            )),
            _ => {
                let size = [400, 3_000, 20_000, 120_000][dice.roll(4)];
                put(format!(
                    r#"{{"type":"user","cwd":"{cwd}","timestamp":"{time}","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"t{n}","content":"{}"}}]}}}}"#,
                    tool_result(dice, size)
                ))
            }
        };
    }
}

/// About 1.5 GB under `root`: one chat of 430 MB, ten of 50 MB and small ones, the largest the newest.
fn make(root: &Path) {
    let mut dice = Dice(0x5eed_cafe);
    let home = root.join("acc-one");
    let mut sizes = vec![430 * MB];
    sizes.extend([50 * MB; 10]);
    while sizes.iter().sum::<u64>() < 1_500 * MB {
        sizes.push(MB / 10 + dice.roll(65) as u64 * MB / 10);
    }
    let now = SystemTime::now();
    for (n, size) in sizes.iter().enumerate() {
        let cwd = format!(r"C:\code\project{}", n % 12);
        let said = match n {
            20 | 60 | 100 => Some("the budget for an invoice"),
            30 | 70 => Some("only a budget"),
            _ => None,
        };
        let path = home
            .join("projects")
            .join(crate::sessions::slug(&cwd))
            .join(format!("{n:08x}-1111-4111-8111-111111111111.jsonl"));
        write_chat(&path, &cwd, *size, said, &mut dice);
        let file = File::options().write(true).open(&path).unwrap();
        file.set_modified(now - Duration::from_secs(60 * n as u64))
            .unwrap();
    }
}

/// What the process holds for itself now, in bytes.
#[cfg(windows)]
fn private_bytes() -> u64 {
    #[repr(C)]
    #[derive(Default)]
    struct Counters {
        cb: u32,
        faults: u32,
        sizes: [usize; 8],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn K32GetProcessMemoryInfo(
            process: *mut std::ffi::c_void,
            out: *mut Counters,
            size: u32,
        ) -> i32;
    }
    let mut out = Counters::default();
    let size = u32::try_from(size_of::<Counters>()).unwrap();
    out.cb = size;
    // SAFETY: a plain query of this process into a struct of the size it is told.
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &raw mut out, size) };
    // PagefileUsage: peak and current working set, four pool counts, then this.
    out.sizes[6] as u64
}

#[cfg(unix)]
fn private_bytes() -> u64 {
    0
}

/// Runs `work` and gives its time and the most memory it took above what there was before.
fn cost(work: impl FnOnce() -> usize) -> (Duration, u64, usize) {
    let rest = private_bytes();
    let (peak, stop) = (
        Arc::new(AtomicU64::new(rest)),
        Arc::new(AtomicBool::new(false)),
    );
    let watch = {
        let (peak, stop) = (Arc::clone(&peak), Arc::clone(&stop));
        thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                peak.fetch_max(private_bytes(), Ordering::Relaxed);
                thread::sleep(Duration::from_millis(1));
            }
        })
    };
    let started = Instant::now();
    let found = work();
    let took = started.elapsed();
    stop.store(true, Ordering::Relaxed);
    watch.join().unwrap();
    (
        took,
        peak.load(Ordering::Relaxed).saturating_sub(rest),
        found,
    )
}

fn sources(root: &Path) -> Places {
    Places {
        sources: vec![Source {
            account: Some(1),
            config_dir: root.join("acc-one"),
        }],
        folders: Vec::new(),
    }
}

fn search(finder: &ChatFinder, root: &Path, query: &str) -> usize {
    let (tx, rx) = mpsc::channel();
    finder.search(sources(root), query, HashMap::new, move |batch| {
        let _ = tx.send(batch);
    });
    let mut found = 0;
    for batch in rx {
        match batch {
            Batch::Found { chats, .. } => found += chats.len(),
            Batch::Done { .. } => break,
            Batch::Antigravity { .. } => {}
        }
    }
    found
}

/// How long a search goes on once it is not wanted any more, `after` it began; `None` when it had ended by then.
fn cancel(finder: &ChatFinder, root: &Path, query: &str, after: u64) -> Option<Duration> {
    // The sender goes with the thread, so the receiver hears of its end.
    let (tx, rx) = mpsc::channel::<()>();
    finder.search(sources(root), query, HashMap::new, move |_| {
        let _ = &tx;
    });
    thread::sleep(Duration::from_millis(after));
    if rx.try_recv() == Err(mpsc::TryRecvError::Disconnected) {
        return None;
    }
    let started = Instant::now();
    finder.search(
        sources(root),
        "11111111-0000-4000-8000-000000000000",
        HashMap::new,
        |_| {},
    );
    let _ = rx.recv();
    Some(started.elapsed())
}

/// Prints what each search costs, three times each, and the longest any of them went on after a cancel.
fn report(root: &Path, searches: &[(&str, &str)]) {
    let finder = ChatFinder::default();
    // Once over all of it, so the disk's cache has the files.
    search(&finder, root, "qzjxkw");
    finder.close();
    for (name, query) in searches {
        let runs: Vec<_> = (0..3)
            .map(|_| cost(|| search(&finder, root, query)))
            .collect();
        let times: Vec<_> = runs
            .iter()
            .map(|r| format!("{:.2} s", r.0.as_secs_f64()))
            .collect();
        let most = runs.iter().map(|r| r.1).max().unwrap_or(0) / MB;
        println!(
            "{name:<32} {:<26} {most:>5} MB  {} chats",
            times.join("  "),
            runs[0].2
        );
    }
    for (_, query) in searches {
        // The newest chat is the largest, so all of these fall into it.
        let waits: Vec<_> = [5, 15, 30, 45, 60, 80, 100, 120]
            .into_iter()
            .filter_map(|after| {
                // Nothing is known of the chats, as when the dialog has just opened.
                finder.close();
                cancel(&finder, root, query, after)
            })
            .collect();
        println!(
            "cancelled, {query:<20} {:>6.1} ms at most, {} of 8 while it ran",
            waits.iter().max().map_or(0.0, |w| w.as_secs_f64() * 1000.0),
            waits.len()
        );
    }
}

/// Times and weighs searches over a folder of made-up chats, which it makes when the folder is empty; prints them.
#[test]
#[ignore = "benchmark: FINDCHAT_BENCH_DIR=<empty folder with 1.6 GB free> cargo test --release --lib bench_ -- --ignored --nocapture"]
fn bench_first_list_then_search() {
    let Some(root) = std::env::var_os("FINDCHAT_BENCH_DIR").map(PathBuf::from) else {
        return;
    };
    if !root.join("acc-one").exists() {
        make(&root);
        println!("made the chats");
    }
    report(
        &root,
        &[
            ("first list", ""),
            ("one word, 5 hits", "budget"),
            ("two words, 3 hits", "budget invoice"),
            ("one word, no hit", "qzjxkw"),
            ("one common half, no hit", "inzzle"),
            ("two words, no hit", "qzjxkw invqqq"),
            ("two words, one common, no hit", "message qzjxkw"),
            ("a word in every chat", "because"),
        ],
    );
}

/// The same over the chats that ask the most: messages as long as a line may be, and a line that never ends.
#[test]
#[ignore = "benchmark: FINDCHAT_BENCH_DIR=<folder with 0.6 GB free> cargo test --release --lib bench_ -- --ignored --nocapture"]
fn bench_long_lines() {
    let Some(root) = std::env::var_os("FINDCHAT_BENCH_DIR").map(PathBuf::from) else {
        return;
    };
    let root = root.join("long-lines");
    if !root.exists() {
        let folder = root.join("acc-one").join("projects").join("C--code-long");
        fs::create_dir_all(&folder).unwrap();
        let mut dice = Dice(0x5eed_cafe);
        let text = sentence(&mut dice, 700_000);
        let long = |kind: &str| {
            let cut = &text[..4 * 1024 * 1024 - 200];
            format!(r#"{{"type":"{kind}","message":{{"content":"{cut}"}}}}"#)
        };
        // Its first message is the last line, so all before it are parsed for a title, and its end has no time.
        let mut parsed = [long("assistant"), "\n".to_owned()].concat().repeat(60);
        parsed.push_str(&long("user"));
        fs::write(
            folder.join("00000001-1111-4111-8111-111111111111.jsonl"),
            parsed,
        )
        .unwrap();
        let endless = text.repeat(60);
        fs::write(
            folder.join("00000002-1111-4111-8111-111111111111.jsonl"),
            endless,
        )
        .unwrap();
    }
    report(
        &root,
        &[
            ("first list", ""),
            ("one word, no hit", "qzjxkw"),
            ("a typo of a word", "becaues"),
            ("two words, one common, no hit", "message qzjxkw"),
            (
                "five words, three hits",
                "because terminal qzjxkw invqqq which",
            ),
        ],
    );
}
