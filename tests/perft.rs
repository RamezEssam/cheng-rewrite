//! Compares the move generator with published perft totals.
//!
//! The deep test is slow, so it has to be asked for:
//! `cargo test --release --test perft -- --ignored`

use cheng::perft::{divide, perft};
use cheng::position::Position;

/// A FEN with its totals for depth 1, 2, 3, ...
#[rustfmt::skip]
const POSITIONS: [(&str, &[u64]); 7] = [
    (
        Position::START_FEN,
        &[20, 400, 8_902, 197_281, 4_865_609, 119_060_324],
    ),
    (
        "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
        &[48, 2_039, 97_862, 4_085_603, 193_690_690],
    ),
    (
        "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
        &[14, 191, 2_812, 43_238, 674_624, 11_030_083, 178_633_661],
    ),
    (
        "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1",
        &[6, 264, 9_467, 422_333, 15_833_292],
    ),
    // the same position with the colors swapped, so the totals must not change
    (
        "r2q1rk1/pP1p2pp/Q4n2/bbp1p3/Np6/1B3NBn/pPPP1PPP/R3K2R b KQ - 0 1",
        &[6, 264, 9_467, 422_333, 15_833_292],
    ),
    (
        "rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8",
        &[44, 1_486, 62_379, 2_103_487, 89_941_194],
    ),
    (
        "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10",
        &[46, 2_079, 89_890, 3_894_594, 164_075_551],
    ),
];

/// Checks every total up to `limit`.
fn check(limit: u64) {
    for (fen, totals) in POSITIONS {
        let position = Position::from_fen(fen).unwrap();
        for (depth, &expected) in (1..).zip(totals) {
            if expected <= limit {
                assert_eq!(perft(&position, depth), expected, "{fen} depth {depth}");
            }
        }
    }
}

#[test]
fn shallow() {
    check(500_000);
}

#[test]
#[ignore = "slow: run with --release"]
fn deep() {
    check(u64::MAX);
}

#[test]
fn depth_zero_counts_the_position_itself() {
    let position = Position::from_fen(Position::START_FEN).unwrap();
    assert_eq!(perft(&position, 0), 1);
}

#[test]
fn finished_games_count_zero() {
    for fen in [
        "R5k1/5ppp/8/8/8/8/8/K7 b - - 0 1", // checkmate
        "7k/5Q2/8/8/8/8/8/K7 b - - 0 1",    // stalemate
    ] {
        let position = Position::from_fen(fen).unwrap();
        assert_eq!(perft(&position, 1), 0, "{fen}");
        assert_eq!(perft(&position, 3), 0, "{fen}");
        assert!(divide(&position, 1).is_empty(), "{fen}");
    }
}

#[test]
fn divide_adds_up_to_perft() {
    for (fen, totals) in POSITIONS {
        let parts = divide(&Position::from_fen(fen).unwrap(), 3);
        assert_eq!(parts.len() as u64, totals[0], "{fen}");
        let sum: u64 = parts.iter().map(|(_, count)| count).sum();
        assert_eq!(sum, totals[2], "{fen}");
    }
}

#[test]
fn divide_at_depth_one_counts_each_move_once() {
    let position = Position::from_fen(Position::START_FEN).unwrap();
    assert!(divide(&position, 1).iter().all(|&(_, count)| count == 1));
}
