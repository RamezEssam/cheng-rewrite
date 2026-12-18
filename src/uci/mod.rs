//! The Universal Chess Interface: how a GUI talks to the engine.
//!
//! The main thread only reads commands, and each search runs on a thread of its
//! own. So `stop`, `isready` and `quit` work at any moment.

mod command;

use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};

use crate::bench;
use crate::chess_move::Move;
use crate::eval::evaluate;
use crate::nnue::{Network, NnueEvaluator};
use crate::perft::divide;
use crate::position::{History, Position};
use crate::search::{STACK_SIZE, SearchResult, SharedSearch, TranspositionTable, mate_distance};
use command::{Command, GoOptions};

/// The size of the transposition table in megabytes.
const DEFAULT_HASH: usize = 16;
const MAX_HASH: usize = 4_096;

/// The network of Stockfish 13.
const DEFAULT_NETWORK: &str = "networks/nn-62ef826d1a6d.nnue";

const MAX_THREADS: usize = 256;

/// Reads commands from `input` until `quit` or the end of it.
///
/// # Errors
///
/// If reading fails.
pub fn run(mut input: impl BufRead, output: impl Write + Send + 'static) -> io::Result<()> {
    let mut engine = Engine::new(output);
    let mut line = Vec::new();
    // The end of the input means that the GUI is gone.
    while input.read_until(b'\n', &mut line)? > 0 {
        let command = Command::parse(&String::from_utf8_lossy(&line));
        line.clear();
        match command {
            Ok(Command::Quit) => break,
            Ok(command) => engine.execute(command),
            Err(error) => engine.output.error(&error),
        }
    }
    engine.stop_search();
    Ok(())
}

/// A line-by-line output that several threads can write to.
struct Output<W>(Arc<Mutex<W>>);

impl<W> Clone for Output<W> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<W: Write> Output<W> {
    /// Writes a whole line at once, so that lines never get mixed up.
    fn line(&self, text: &str) {
        let mut output = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // If nobody is listening any more, the input ends too, and with it the
        // program. There's no one to report the error to.
        let _ = writeln!(output, "{text}").and_then(|()| output.flush());
    }

    /// Reports a problem in a form that every GUI accepts.
    fn error(&self, text: &str) {
        self.line(&format!("info string error: {text}"));
    }
}

struct Engine<W> {
    output: Output<W>,
    position: Position,
    history: History,
    /// Lent to the search thread while it's running.
    table: Option<TranspositionTable>,
    search: Option<RunningSearch>,
    threads: usize,
    use_nnue: bool,
    network_file: String,
    /// Loaded only while `use_nnue` is on.
    network: Option<Arc<Network>>,
}

struct RunningSearch {
    stop: Arc<AtomicBool>,
    /// Gives the table back at the end.
    thread: JoinHandle<TranspositionTable>,
}

impl<W: Write + Send + 'static> Engine<W> {
    fn new(output: W) -> Self {
        Self {
            output: Output(Arc::new(Mutex::new(output))),
            position: start_position(),
            history: History::new(),
            table: None,
            search: None,
            threads: 1,
            use_nnue: false,
            network_file: DEFAULT_NETWORK.to_owned(),
            network: None,
        }
    }

    fn execute(&mut self, command: Command) {
        match command {
            // answered at once, even while searching
            Command::Uci => self.introduce(),
            Command::IsReady => self.output.line("readyok"),
            Command::Print => self.output.line(&self.position.to_string()),
            Command::Evaluate => {
                let (score, kind) = match &self.network {
                    Some(network) => {
                        let mut evaluator = NnueEvaluator::new(Arc::clone(network));
                        (evaluator.evaluate(&self.position), "NNUE")
                    }
                    None => (evaluate(&self.position), "classical"),
                };
                let text = format!("{score} centipawns for the side to move ({kind})");
                self.output.line(&text);
            }
            Command::Nothing => {}
            Command::Stop | Command::Quit => self.stop_search(),
            // everything else ends a running search first
            Command::NewGame => {
                self.stop_search();
                self.position = start_position();
                self.history = History::new();
                if let Some(table) = &mut self.table {
                    table.clear();
                }
            }
            Command::Position { fen, moves } => {
                self.stop_search();
                if let Err(error) = self.set_position(&fen, &moves) {
                    self.output.error(&error);
                }
            }
            Command::Go(options) => {
                self.stop_search();
                self.start_search(&options);
            }
            Command::Perft(depth) => {
                self.stop_search();
                self.perft(depth);
            }
            Command::SetOption { name, value } => {
                self.stop_search();
                if let Err(error) = self.set_option(&name, &value) {
                    self.output.error(&error);
                }
            }
            Command::Bench => {
                self.stop_search();
                let (nodes, time) = bench::run(bench::DEPTH);
                self.output.line(&bench::summary(nodes, time));
            }
        }
    }

    fn introduce(&self) {
        let version = env!("CARGO_PKG_VERSION");
        self.output.line(&format!("id name cheng {version}"));
        self.output.line("id author Ramez Essam");
        self.output.line(&format!(
            "option name Hash type spin default {DEFAULT_HASH} min 1 max {MAX_HASH}"
        ));
        self.output.line(&format!(
            "option name Threads type spin default 1 min 1 max {MAX_THREADS}"
        ));
        self.output
            .line("option name Use NNUE type check default false");
        self.output.line(&format!(
            "option name EvalFile type string default {DEFAULT_NETWORK}"
        ));
        self.output.line("uciok");
    }

    /// If anything is wrong, the old position stays.
    fn set_position(&mut self, fen: &str, moves: &[String]) -> Result<(), String> {
        let mut position = Position::from_fen(fen).map_err(|error| error.to_string())?;
        let mut history = History::new();
        for text in moves {
            let legal_moves = position.legal_moves();
            let mv = legal_moves
                .iter()
                .find(|mv| mv.to_string() == *text)
                .ok_or_else(|| format!("illegal move {text:?} in {}", position.to_fen()))?;
            history.push(&position);
            position = position.make_move(*mv);
        }
        self.position = position;
        self.history = history;
        Ok(())
    }

    fn set_option(&mut self, name: &str, value: &str) -> Result<(), String> {
        // option names ignore case
        match name.to_ascii_lowercase().as_str() {
            "hash" => {
                let megabytes: usize = value
                    .parse()
                    .map_err(|_| format!("bad value {value:?} for Hash"))?;
                // free the old table before making room for the new one
                self.table = None;
                self.table = Some(TranspositionTable::new(megabytes.clamp(1, MAX_HASH)));
                Ok(())
            }
            "threads" => {
                let threads: usize = value
                    .parse()
                    .map_err(|_| format!("bad value {value:?} for Threads"))?;
                self.threads = threads.clamp(1, MAX_THREADS);
                Ok(())
            }
            "use nnue" => {
                self.use_nnue = match value.to_ascii_lowercase().as_str() {
                    "true" => true,
                    "false" => false,
                    _ => return Err(format!("bad value {value:?} for Use NNUE")),
                };
                self.update_network()
            }
            "evalfile" => {
                value.clone_into(&mut self.network_file);
                self.update_network()
            }
            _ => Err(format!("unknown option {name:?}")),
        }
    }

    /// Loads the network or drops it, depending on the options. If loading
    /// fails, the hand-written evaluation stays in use.
    fn update_network(&mut self) -> Result<(), String> {
        self.network = None;
        // scores from different evaluations must not be mixed
        if let Some(table) = &mut self.table {
            table.clear();
        }
        if self.use_nnue {
            let path = find_file(&self.network_file);
            let network = Network::load(&path)
                .map_err(|error| format!("{error}. Using the classical evaluation."))?;
            self.network = Some(Arc::new(network));
            self.output
                .line(&format!("info string using NNUE from {}", path.display()));
        }
        Ok(())
    }

    fn start_search(&mut self, options: &GoOptions) {
        let limits = options.limits(self.position.side_to_move());
        let wait_for_stop = options.infinite;
        let position = self.position.clone();
        let history = self.history.clone();
        let output = self.output.clone();
        let network = self.network.clone();
        let threads = self.threads;
        let table = self
            .table
            .take()
            .unwrap_or_else(|| TranspositionTable::new(DEFAULT_HASH));
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);

        let search = move || {
            let shared = SharedSearch {
                table: &table,
                history: &history,
                network,
                stop: Arc::clone(&stop_flag),
            };
            let result = shared.run(threads, &position, &limits, |result| {
                output.line(&info(result));
            });
            // an infinite search may only answer once it's told to
            while wait_for_stop && !stop_flag.load(Ordering::Relaxed) {
                thread::park();
            }
            let best_move = result.best_move.unwrap_or(Move::NULL);
            output.line(&format!("bestmove {best_move}"));
            table
        };
        match thread::Builder::new().stack_size(STACK_SIZE).spawn(search) {
            Ok(thread) => self.search = Some(RunningSearch { stop, thread }),
            Err(error) => self.output.error(&format!("can't start a search: {error}")),
        }
    }

    /// Ends the running search, if any, and waits until it has answered.
    fn stop_search(&mut self) {
        if let Some(search) = self.search.take() {
            search.stop.store(true, Ordering::Relaxed);
            search.thread.thread().unpark();
            self.table = search.thread.join().ok();
        }
    }

    fn perft(&self, depth: u32) {
        if depth == 0 {
            self.output.error("perft needs a depth of at least 1");
            return;
        }
        let mut total = 0;
        for (mv, count) in divide(&self.position, depth) {
            self.output.line(&format!("{mv}: {count}"));
            total += count;
        }
        self.output.line(&format!("total: {total}"));
    }
}

/// A relative path counts from the current folder or, if there is no such file,
/// from the folder of the program. GUIs start engines from all kinds of places.
fn find_file(file: &str) -> PathBuf {
    let path = Path::new(file);
    let program = std::env::current_exe().unwrap_or_default();
    let beside_program = program.with_file_name("").join(path);
    if !path.exists() && beside_program.exists() {
        beside_program
    } else {
        path.to_owned()
    }
}

fn start_position() -> Position {
    Position::from_fen(Position::START_FEN).expect("the start position is valid")
}

/// One line about a finished depth.
fn info(result: &SearchResult) -> String {
    let score = match mate_distance(result.score) {
        Some(moves) => format!("mate {moves}"),
        None => format!("cp {}", result.score),
    };
    let mut line = format!(
        "info depth {} seldepth {} score {score} nodes {} nps {} time {} hashfull {}",
        result.depth,
        result.selective_depth,
        result.nodes,
        bench::nodes_per_second(result.nodes, result.time),
        result.time.as_millis(),
        result.table_permille,
    );
    if !result.pv.is_empty() {
        line += " pv";
    }
    for mv in &result.pv {
        line.push(' ');
        line += &mv.to_string();
    }
    line
}
