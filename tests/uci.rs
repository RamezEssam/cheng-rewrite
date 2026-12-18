//! Runs the real program and talks to it through pipes, like a GUI does.
//!
//! The old engine couldn't see `stop` through a pipe on Windows, and lost any
//! other command that arrived during a search.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::thread;
use std::time::{Duration, Instant};

/// Far more than any answer should need, so a hanging engine fails the test.
const PATIENCE: Duration = Duration::from_secs(20);

const KIWIPETE: &str = "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1";

struct Engine {
    process: Child,
    input: Option<ChildStdin>,
    output: Receiver<String>,
}

impl Engine {
    fn start() -> Self {
        let mut process = Command::new(env!("CARGO_BIN_EXE_cheng"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = BufReader::new(process.stdout.take().unwrap());
        let (sender, output) = channel();
        thread::spawn(move || {
            for line in stdout.lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        let input = process.stdin.take();
        Self {
            process,
            input,
            output,
        }
    }

    fn send(&mut self, line: &str) {
        let input = self.input.as_mut().unwrap();
        writeln!(input, "{line}").unwrap();
        input.flush().unwrap();
    }

    /// Every line up to the first that starts with `prefix`, that one included.
    #[track_caller]
    fn read_until(&self, prefix: &str) -> Vec<String> {
        let mut lines = Vec::new();
        loop {
            match self.output.recv_timeout(PATIENCE) {
                Ok(line) => lines.push(line),
                Err(error) => panic!("no {prefix:?} ({error}), only {lines:#?}"),
            }
            if lines.last().unwrap().starts_with(prefix) {
                return lines;
            }
        }
    }

    /// Sends a `go` command and returns the move it leads to.
    #[track_caller]
    fn best_move(&mut self, go: &str) -> String {
        self.send(go);
        let lines = self.read_until("bestmove");
        lines.last().unwrap()["bestmove ".len()..].to_owned()
    }

    #[track_caller]
    fn assert_alive(&mut self) {
        self.send("isready");
        self.read_until("readyok");
    }

    #[track_caller]
    fn assert_exits(&mut self) {
        let start = Instant::now();
        while start.elapsed() < PATIENCE {
            if let Some(status) = self.process.try_wait().unwrap() {
                assert!(status.success(), "{status}");
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("still running");
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // only matters if a test failed
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

#[test]
fn introduces_itself() {
    let mut engine = Engine::start();
    engine.send("uci");
    let lines = engine.read_until("uciok");
    assert!(lines[0].starts_with("id name cheng"), "{lines:?}");
    assert!(lines.iter().any(|l| l.starts_with("id author ")));
    assert!(lines.iter().any(|l| l.starts_with("option name Hash ")));
    engine.assert_alive();
}

#[test]
fn stop_and_isready_work_during_a_search() {
    let mut engine = Engine::start();
    engine.send(&format!("position fen {KIWIPETE}"));
    engine.send("go infinite");
    engine.read_until("info depth 3");
    // the search goes on after isready
    engine.send("isready");
    let lines = engine.read_until("readyok");
    assert!(!lines.iter().any(|line| line.starts_with("bestmove")));
    engine.read_until("info depth 5");

    let start = Instant::now();
    engine.send("stop");
    engine.read_until("bestmove");
    assert!(start.elapsed() < Duration::from_secs(2));
    engine.assert_alive();
}

#[test]
fn infinite_search_waits_for_stop_even_with_nothing_to_do() {
    let mut engine = Engine::start();
    // already checkmate
    engine.send("position fen R5k1/5ppp/8/8/8/8/8/K7 b - - 0 1");
    engine.send("go infinite");
    engine.read_until("info depth 1 seldepth 0 score mate 0");
    let early = engine.output.recv_timeout(Duration::from_millis(300));
    assert_eq!(early, Err(RecvTimeoutError::Timeout));
    engine.send("stop");
    engine.read_until("bestmove 0000");
}

#[test]
fn quit_ends_the_program_during_a_search() {
    let mut engine = Engine::start();
    engine.send("go infinite");
    engine.read_until("info depth 3");
    engine.send("quit");
    engine.assert_exits();
}

#[test]
fn closed_input_ends_the_program() {
    // the old engine kept a CPU core busy forever when the GUI crashed
    let mut engine = Engine::start();
    engine.send("go infinite");
    engine.read_until("info depth 3");
    engine.input = None;
    engine.assert_exits();
}

#[test]
fn reports_mates_and_lowercase_promotions() {
    let mut engine = Engine::start();
    engine.send("position fen 6k1/5ppp/8/8/8/8/8/R3K3 w - - 0 1");
    engine.send("go depth 3");
    let lines = engine.read_until("bestmove a1a8");
    let has_mate = |line: &String| line.contains(" score mate 1 ");
    assert!(lines.iter().any(has_mate), "{lines:?}");

    engine.send("position fen 8/P6k/8/8/8/8/8/K7 w - - 0 1");
    assert_eq!(engine.best_move("go depth 4"), "a7a8q");
}

#[test]
fn bad_input_is_reported_and_survived() {
    let mut engine = Engine::start();
    for line in [
        "nonsense",
        "position fen hello",
        "position startpos moves e2e5",
        "go depth banana",
        "setoption name Hash value lots",
        "setoption name Nothing value 1",
    ] {
        engine.send(line);
        engine.read_until("info string error");
        engine.assert_alive();
    }
    // a bad position leaves the old one in place
    engine.send("position startpos moves e2e4");
    engine.send("position startpos moves e2e4 e2e4");
    engine.read_until("info string error: illegal move");
    engine.send("d");
    let lines = engine.read_until("FEN:");
    assert!(lines.last().unwrap().contains("4P3"), "{lines:?}");
}

#[test]
fn several_threads() {
    let mut engine = Engine::start();
    engine.send("setoption name Threads value 4");
    engine.send(&format!("position fen {KIWIPETE}"));
    assert_ne!(engine.best_move("go depth 8"), "0000");
    // all of them stop at once, also when the program ends
    engine.send("go infinite");
    engine.read_until("info depth 5");
    let start = Instant::now();
    engine.send("stop");
    engine.read_until("bestmove");
    assert!(start.elapsed() < Duration::from_secs(2));
    engine.send("setoption name Threads value many");
    engine.read_until("info string error");
    engine.send("go infinite");
    engine.read_until("info depth 3");
    engine.send("quit");
    engine.assert_exits();
}

#[test]
fn nnue_is_optional() {
    let mut engine = Engine::start();
    engine.send("uci");
    let lines = engine.read_until("uciok");
    let option = "option name Use NNUE type check default false";
    assert!(lines.iter().any(|line| line == option), "{lines:?}");
    engine.send("eval");
    assert!(engine.read_until("0 centi")[0].ends_with("(classical)"));

    // without a usable file it says so and goes on as before
    engine.send("setoption name EvalFile value no-such-file.nnue");
    engine.send("setoption name Use NNUE value true");
    let error = engine.read_until("info string error");
    assert!(error[0].contains("no-such-file.nnue"), "{error:?}");
    engine.send("eval");
    assert!(engine.read_until("0 centi")[0].ends_with("(classical)"));
    assert_ne!(engine.best_move("go depth 3"), "0000");
    engine.send("setoption name Use NNUE value maybe");
    engine.read_until("info string error");
}

#[test]
fn repetitions_before_the_search_count() {
    // Black is losing, but going back to h8 repeats the position. The old
    // engine forgot the earlier moves when the game started from a FEN.
    let mut engine = Engine::start();
    engine.send("position fen 7k/8/8/8/8/8/R7/K7 w - - 0 1 moves a2b2 h8g8 b2a2");
    engine.send("go depth 4");
    let lines = engine.read_until("bestmove");
    assert_eq!(lines.last().unwrap(), "bestmove g8h8");
    assert!(lines[lines.len() - 2].contains("score cp 0 "), "{lines:?}");
}

#[test]
fn clock_and_options() {
    let mut engine = Engine::start();
    engine.send("setoption name Hash value 8");
    engine.send("ucinewgame");
    engine.send("position startpos moves e2e4");
    // White's clock would allow far more, but it's Black's turn
    let start = Instant::now();
    engine.best_move("go wtime 3600000 btime 1000 winc 0 binc 0");
    assert!(start.elapsed() < Duration::from_secs(2));
    // the old engine needed wtime first, and crashed on a negative time
    engine.best_move("go movestogo 5 btime -20 wtime 1000");
    engine.assert_alive();
}

#[test]
fn perft_command() {
    let mut engine = Engine::start();
    engine.send(&format!("position fen {KIWIPETE}"));
    engine.send("go perft 3");
    let lines = engine.read_until("total:");
    assert_eq!(lines.last().unwrap(), "total: 97862");
    // one line for each of the 48 moves, and the total
    assert_eq!(lines.len(), 49);
}

#[test]
fn plays_a_game_against_itself() {
    let mut engine = Engine::start();
    engine.send("ucinewgame");
    let mut moves = String::new();
    for _ in 0..60 {
        engine.send(&format!("position startpos moves{moves}"));
        let mv = engine.best_move("go movetime 20");
        if mv == "0000" {
            break;
        }
        moves = format!("{moves} {mv}");
    }
    // an illegal move anywhere would be reported here
    engine.send(&format!("position startpos moves{moves}"));
    engine.send("isready");
    assert_eq!(engine.read_until("readyok"), ["readyok"]);
}
