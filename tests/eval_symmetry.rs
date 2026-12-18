//! Swapping the colors must not change the evaluation for the side to move.
//! This catches almost any sign or square-flipping mistake.

use cheng::eval::evaluate;
use cheng::position::Position;

const POSITIONS: [&str; 13] = [
    Position::START_FEN,
    "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
    "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
    "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1",
    "rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8",
    "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10",
    "rnbqkbnr/ppp1pppp/8/8/3pP3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 3",
    // lopsided pawn structures and endgames
    "4k3/pp4p1/4p3/P2pP3/3P4/8/5PPP/4K3 b - - 0 30",
    "8/5k2/3p4/1p1Pp2p/pP2Pp1P/P4P1K/8/8 b - - 99 50",
    "2r3k1/5ppp/8/1R6/8/2P5/5PPP/6K1 w - - 0 30",
    // drawish endings: the wrong bishop, and bishops on opposite colors
    "8/6kP/8/5B1K/8/8/8/8 b - - 0 1",
    "5b1k/7P/4P3/8/4BK2/8/8/8 w - - 0 66",
    "5r1k/3R3P/6B1/3Kp3/5P2/8/1b6/8 w - - 0 56",
];

/// The same position with the colors swapped and the board turned upside down.
fn mirrored(fen: &str) -> String {
    let swap_case = |text: &str| -> String {
        let swap = |c: char| {
            if c.is_ascii_uppercase() {
                c.to_ascii_lowercase()
            } else {
                c.to_ascii_uppercase()
            }
        };
        text.chars().map(swap).collect()
    };
    let fields: Vec<&str> = fen.split(' ').collect();
    let rows: Vec<String> = fields[0].split('/').rev().map(swap_case).collect();
    let side = if fields[1] == "w" { "b" } else { "w" };
    let castling = swap_case(fields[2]);
    let en_passant = fields[3]
        .replace('3', "?")
        .replace('6', "3")
        .replace('?', "6");
    format!("{} {side} {castling} {en_passant} 0 1", rows.join("/"))
}

#[test]
fn mirrored_positions_score_the_same() {
    for fen in POSITIONS {
        let position = Position::from_fen(fen).unwrap();
        let mirror = Position::from_fen(&mirrored(fen)).unwrap();
        assert_eq!(evaluate(&position), evaluate(&mirror), "{fen}");

        // and the same for every position one move later
        for &mv in &position.legal_moves() {
            let next = position.make_move(mv);
            let mirror = Position::from_fen(&mirrored(&next.to_fen())).unwrap();
            assert_eq!(evaluate(&next), evaluate(&mirror), "{fen} {mv}");
        }
    }
}

#[test]
fn mirroring_twice_gives_the_position_back() {
    for fen in POSITIONS {
        let original = Position::from_fen(fen).unwrap();
        let twice = Position::from_fen(&mirrored(&mirrored(fen))).unwrap();
        assert_eq!(original.hash(), twice.hash(), "{fen}");
    }
}
