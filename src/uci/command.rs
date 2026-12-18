//! Turning a line of text into a command.

use std::str::FromStr;
use std::time::Duration;

use crate::position::Position;
use crate::search::{Clock, SearchLimits};
use crate::types::Color;

/// What the GUI, or a person at the keyboard, can ask for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Command {
    Uci,
    IsReady,
    NewGame,
    Position {
        fen: String,
        moves: Vec<String>,
    },
    Go(GoOptions),
    Perft(u32),
    Stop,
    Quit,
    SetOption {
        name: String,
        value: String,
    },
    Print,
    Evaluate,
    Bench,
    /// An empty line, or something that is fine to ignore.
    Nothing,
}

/// The arguments of `go`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct GoOptions {
    pub(super) infinite: bool,
    depth: Option<u16>,
    nodes: Option<u64>,
    move_time: Option<Duration>,
    /// The clocks and increments, White's first.
    time: [Option<Duration>; Color::COUNT],
    increment: [Duration; Color::COUNT],
    moves_to_go: Option<u32>,
}

impl GoOptions {
    /// The limits for a search by `side`.
    pub(super) fn limits(&self, side: Color) -> SearchLimits {
        if self.infinite {
            return SearchLimits::default();
        }
        SearchLimits {
            depth: self.depth,
            nodes: self.nodes,
            move_time: self.move_time,
            clock: self.time[side.index()].map(|remaining| Clock {
                remaining,
                increment: self.increment[side.index()],
                moves_to_go: self.moves_to_go,
            }),
        }
    }
}

impl Command {
    /// Parses one line. The error says what is wrong with it.
    pub(super) fn parse(line: &str) -> Result<Self, String> {
        let mut words = line.split_whitespace();
        let Some(first) = words.next() else {
            return Ok(Self::Nothing);
        };
        match first {
            "uci" => Ok(Self::Uci),
            "isready" => Ok(Self::IsReady),
            "ucinewgame" => Ok(Self::NewGame),
            "position" => parse_position(words),
            "go" => parse_go(words),
            "stop" => Ok(Self::Stop),
            "quit" => Ok(Self::Quit),
            "setoption" => parse_option(words),
            "d" => Ok(Self::Print),
            "eval" => Ok(Self::Evaluate),
            "bench" => Ok(Self::Bench),
            // part of UCI, but with no meaning for this engine
            "debug" | "register" | "ponderhit" => Ok(Self::Nothing),
            _ => Err(format!("unknown command {first:?}")),
        }
    }
}

/// `startpos` or `fen <fen>`, then optionally `moves <move>...`.
fn parse_position<'a>(mut words: impl Iterator<Item = &'a str>) -> Result<Command, String> {
    let kind = words.next().unwrap_or_default();
    // everything up to "moves", which `take_while` also takes off
    let fen: Vec<&str> = words.by_ref().take_while(|&word| word != "moves").collect();
    let fen = match kind {
        "startpos" if fen.is_empty() => Position::START_FEN.to_owned(),
        "fen" => fen.join(" "),
        _ => return Err("expected \"position startpos\" or \"position fen <fen>\"".to_owned()),
    };
    Ok(Command::Position {
        fen,
        moves: words.map(str::to_owned).collect(),
    })
}

/// Any number of limits, in any order.
fn parse_go<'a>(mut words: impl Iterator<Item = &'a str>) -> Result<Command, String> {
    let mut options = GoOptions::default();
    while let Some(word) = words.next() {
        match word {
            "infinite" | "ponder" => options.infinite = true,
            "depth" => options.depth = Some(number(word, words.next())?),
            "nodes" => options.nodes = Some(number(word, words.next())?),
            "movetime" => options.move_time = Some(milliseconds(word, words.next())?),
            "wtime" => options.time[0] = Some(milliseconds(word, words.next())?),
            "btime" => options.time[1] = Some(milliseconds(word, words.next())?),
            "winc" => options.increment[0] = milliseconds(word, words.next())?,
            "binc" => options.increment[1] = milliseconds(word, words.next())?,
            "movestogo" => options.moves_to_go = Some(number(word, words.next())?),
            "perft" => return Ok(Command::Perft(number(word, words.next())?)),
            // UCI says to skip what isn't understood
            _ => {}
        }
    }
    Ok(Command::Go(options))
}

/// `name <name> value <value>`, where both may contain spaces.
fn parse_option<'a>(mut words: impl Iterator<Item = &'a str>) -> Result<Command, String> {
    if words.next() != Some("name") {
        return Err("expected \"setoption name <name> value <value>\"".to_owned());
    }
    let name: Vec<&str> = words.by_ref().take_while(|&word| word != "value").collect();
    let value: Vec<&str> = words.collect();
    Ok(Command::SetOption {
        name: name.join(" "),
        value: value.join(" "),
    })
}

fn number<T: FromStr>(name: &str, word: Option<&str>) -> Result<T, String> {
    let word = word.unwrap_or_default();
    word.parse()
        .map_err(|_| format!("bad value {word:?} for {name}"))
}

/// Some GUIs send a negative time when the clock has run out.
fn milliseconds(name: &str, word: Option<&str>) -> Result<Duration, String> {
    let time: i64 = number(name, word)?;
    Ok(Duration::from_millis(time.max(0).unsigned_abs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Command {
        Command::parse(line).unwrap_or_else(|error| panic!("{line:?}: {error}"))
    }

    fn limits(line: &str, side: Color) -> SearchLimits {
        match parse(line) {
            Command::Go(options) => options.limits(side),
            other => panic!("{other:?}"),
        }
    }

    fn ms(milliseconds: u64) -> Duration {
        Duration::from_millis(milliseconds)
    }

    #[test]
    fn simple_commands() {
        assert_eq!(parse("uci"), Command::Uci);
        assert_eq!(parse("  isready \r\n"), Command::IsReady);
        assert_eq!(parse("ucinewgame"), Command::NewGame);
        assert_eq!(parse("stop"), Command::Stop);
        assert_eq!(parse("quit"), Command::Quit);
        for line in ["", "   ", "debug on", "ponderhit"] {
            assert_eq!(parse(line), Command::Nothing, "{line:?}");
        }
        for line in ["hello", "ucix", "QUIT", "dd"] {
            assert!(Command::parse(line).is_err(), "{line:?}");
        }
    }

    #[test]
    fn positions() {
        let position = |fen: &str, moves: &[&str]| Command::Position {
            fen: fen.to_owned(),
            moves: moves.iter().map(|&mv| mv.to_owned()).collect(),
        };
        let start = Position::START_FEN;
        assert_eq!(parse("position startpos"), position(start, &[]));
        assert_eq!(parse("position startpos moves"), position(start, &[]));
        // extra spaces used to crash the old engine
        assert_eq!(
            parse("position  startpos   moves  e2e4   e7e5 "),
            position(start, &["e2e4", "e7e5"])
        );
        let fen = "4k3/8/8/8/8/8/8/4K2R w K - 0 1";
        assert_eq!(
            parse(&format!("position fen {fen} moves e1g1")),
            position(fen, &["e1g1"])
        );
        for line in ["position", "position e2e4", "position startpos e2e4"] {
            assert!(Command::parse(line).is_err(), "{line:?}");
        }
    }

    #[test]
    fn go_reads_limits_in_any_order() {
        let line = "go movestogo 20 binc 200 btime 5000 winc 100 wtime 60000";
        assert_eq!(
            limits(line, Color::White).clock,
            Some(Clock {
                remaining: ms(60_000),
                increment: ms(100),
                moves_to_go: Some(20)
            })
        );
        assert_eq!(
            limits(line, Color::Black).clock,
            Some(Clock {
                remaining: ms(5_000),
                increment: ms(200),
                moves_to_go: Some(20)
            })
        );
        assert_eq!(limits("go depth 7", Color::White), SearchLimits::depth(7));
        let both = limits("go nodes 5000 movetime 250", Color::White);
        assert_eq!((both.nodes, both.move_time), (Some(5_000), Some(ms(250))));
    }

    #[test]
    fn go_without_limits() {
        let none = SearchLimits::default();
        assert_eq!(limits("go", Color::White), none);
        assert_eq!(limits("go infinite", Color::White), none);
        // pondering ignores the clock until the opponent has moved
        assert_eq!(limits("go ponder wtime 100 btime 100", Color::White), none);
        // words that aren't understood are skipped
        let line = "go searchmoves e2e4 d2d4 depth 3";
        assert_eq!(limits(line, Color::White), SearchLimits::depth(3));
    }

    #[test]
    fn go_survives_strange_numbers() {
        // a flagged clock used to crash the old engine
        let clock = limits("go wtime -50 btime 100", Color::White).clock;
        assert_eq!(clock.unwrap().remaining, Duration::ZERO);
        for line in ["go depth", "go depth x", "go depth -1", "go wtime 1.5"] {
            assert!(Command::parse(line).is_err(), "{line:?}");
        }
        assert_eq!(parse("go perft 4"), Command::Perft(4));
    }

    #[test]
    fn options() {
        let option = |name: &str, value: &str| Command::SetOption {
            name: name.to_owned(),
            value: value.to_owned(),
        };
        assert_eq!(parse("setoption name Hash value 64"), option("Hash", "64"));
        assert_eq!(parse("setoption name Clear Hash"), option("Clear Hash", ""));
        assert!(Command::parse("setoption Hash 64").is_err());
    }
}
