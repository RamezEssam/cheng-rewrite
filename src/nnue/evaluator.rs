use std::sync::Arc;

use super::{HALF, Network, input_index};
use crate::bitboard::Bitboard;
use crate::eval;
use crate::position::Position;
use crate::types::{Color, Piece, PieceType, Square};

/// Larger than any sensible score, and far away from the mate scores.
const MAX_SCORE: i32 = 10_000;

/// The number of remembered scores, a power of two.
const REMEMBERED: usize = 1 << 16;

/// Every kind of piece except the king.
const KINDS: [PieceType; 5] = [
    PieceType::Pawn,
    PieceType::Knight,
    PieceType::Bishop,
    PieceType::Rook,
    PieceType::Queen,
];

/// Evaluates positions with a network.
///
/// Summing up all the inputs is by far the most work, but two positions that a
/// search looks at in a row differ by only a few pieces. So for each side and
/// king square, the sums of the latest position are kept, together with the
/// pieces they belong to. The next position with the same king square only has to
/// add and subtract the differences.
///
/// The differences are found by comparing the pieces, so it doesn't matter how
/// the search got from one position to the other.
///
/// A search also comes back to the same positions all the time, so the latest
/// scores are remembered too.
pub struct NnueEvaluator {
    network: Arc<Network>,
    /// By side and king square.
    cache: Vec<Sums>,
    /// Hashes with their scores. The lowest bits of the hash give the place.
    scores: Vec<(u64, i32)>,
}

/// The sums for one side, and the pieces they were made from.
#[derive(Clone)]
struct Sums {
    values: [i16; HALF],
    pieces: [[Bitboard; KINDS.len()]; Color::COUNT],
}

impl NnueEvaluator {
    #[must_use]
    pub fn new(network: Arc<Network>) -> Self {
        // with no pieces, only the biases are left
        let empty = Sums {
            values: network.input_biases,
            pieces: [[Bitboard::EMPTY; KINDS.len()]; Color::COUNT],
        };
        Self {
            network,
            cache: vec![empty; Color::COUNT * 64],
            // Every place starts with a hash that belongs to the next one, so
            // that it can't match.
            scores: (1..).map(|hash| (hash, 0)).take(REMEMBERED).collect(),
        }
    }

    /// The score in centipawns for the side to move.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "only the low bits are kept anyway"
    )]
    pub fn evaluate(&mut self, position: &Position) -> i32 {
        let hash = position.hash();
        let place = hash as usize & (REMEMBERED - 1);
        let (remembered, score) = self.scores[place];
        if remembered == hash {
            return score;
        }
        let score = self.calculate(position);
        self.scores[place] = (hash, score);
        score
    }

    fn calculate(&mut self, position: &Position) -> i32 {
        let us = position.side_to_move();
        let ours = self.update(position, us);
        let theirs = self.update(position, !us);
        let score = self
            .network
            .score(&self.cache[ours].values, &self.cache[theirs].values)
            .clamp(-MAX_SCORE, MAX_SCORE);
        eval::correct_drawish(position, score)
    }

    /// Brings the sums for `side` up to date and returns where they are.
    fn update(&mut self, position: &Position, side: Color) -> usize {
        let king = position.king(side);
        let index = side.index() * 64 + king.index();
        let sums = &mut self.cache[index];
        for color in Color::ALL {
            for kind in KINDS {
                let before = &mut sums.pieces[color.index()][kind.index()];
                let now = position.pieces(color, kind);
                let (gone, new) = (*before & !now, now & !*before);
                *before = now;

                let piece = Piece::new(color, kind);
                let weights = |square: Square| {
                    &self.network.input_weights[input_index(side, king, piece, square)]
                };
                for square in gone {
                    for (value, weight) in sums.values.iter_mut().zip(weights(square)) {
                        *value = value.wrapping_sub(*weight);
                    }
                }
                for square in new {
                    for (value, weight) in sums.values.iter_mut().zip(weights(square)) {
                        *value = value.wrapping_add(*weight);
                    }
                }
            }
        }
        index
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::nnue::tests::random_network;

    const POSITIONS: [&str; 5] = [
        Position::START_FEN,
        "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
        "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1",
        "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
        "rnbqkbnr/ppp1pppp/8/8/3pP3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 3",
    ];

    fn parse(fen: &str) -> Position {
        Position::from_fen(fen).unwrap_or_else(|error| panic!("{fen}: {error}"))
    }

    #[test]
    fn updates_match_a_fresh_start() {
        // Castling, promotions, en passant and king moves all come up here. Only
        // the sums are compared, because a score could match by accident.
        let network = Arc::new(random_network());
        let mut evaluator = NnueEvaluator::new(Arc::clone(&network));
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        for fen in POSITIONS {
            for _ in 0..4 {
                let mut position = parse(fen);
                for _ in 0..80 {
                    let mut fresh = NnueEvaluator::new(Arc::clone(&network));
                    for side in Color::ALL {
                        let updated = evaluator.update(&position, side);
                        let expected = fresh.update(&position, side);
                        assert_eq!(
                            evaluator.cache[updated].values, fresh.cache[expected].values,
                            "{position:?}"
                        );
                    }
                    let moves = position.legal_moves();
                    if moves.is_empty() {
                        break;
                    }
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    let choice = usize::try_from(state >> 33).unwrap() % moves.len();
                    position = position.make_move(moves[choice]);
                }
            }
        }
    }

    #[test]
    fn remembered_scores_are_right() {
        let network = Arc::new(random_network());
        let mut evaluator = NnueEvaluator::new(Arc::clone(&network));
        let expected = POSITIONS.map(|fen| evaluator.calculate(&parse(fen)));
        for _ in 0..3 {
            for (fen, expected) in POSITIONS.into_iter().zip(expected) {
                assert_eq!(evaluator.evaluate(&parse(fen)), expected, "{fen}");
            }
        }
    }

    #[test]
    fn turning_the_board_around_changes_nothing() {
        // Swap the colors and turn the board by 180 degrees: the side to move
        // sees exactly the same thing. Castling rights don't matter here.
        let network = Arc::new(random_network());
        for (fen, turned) in [
            (
                "4k3/2p5/8/1N6/8/8/5PP1/R3K2R w - - 0 1",
                "r2k3r/1pp5/8/8/6n1/8/5P2/3K4 b - - 0 1",
            ),
            (
                "8/5k2/8/2q5/8/8/PK6/8 b - - 0 1",
                "8/6kp/8/8/5Q2/8/2K5/8 w - - 0 1",
            ),
        ] {
            let score = |fen| NnueEvaluator::new(Arc::clone(&network)).evaluate(&parse(fen));
            assert_eq!(score(fen), score(turned), "{fen}");
        }
    }

    #[test]
    #[ignore = "needs networks/nn-62ef826d1a6d.nnue"]
    fn real_network_matches_the_reference() {
        // The expected scores come from a separate implementation in Python.
        let network = Network::load(Path::new("networks/nn-62ef826d1a6d.nnue")).unwrap();
        let mut evaluator = NnueEvaluator::new(Arc::new(network));
        for (fen, expected) in REFERENCE {
            assert_eq!(evaluator.evaluate(&parse(fen)), expected, "{fen}");
        }
    }

    const REFERENCE: [(&str, i32); 8] = [
        (Position::START_FEN, 27),
        (
            "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
            -123,
        ),
        (
            "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R b KQkq - 0 1",
            138,
        ),
        ("8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1", 27),
        (
            "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10",
            -15,
        ),
        // without the black queen, and without a white knight
        (
            "rnb1kbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            1_281,
        ),
        (
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKB1R w KQkq - 0 1",
            -414,
        ),
        ("4k3/8/8/8/8/8/4P3/4K3 b - - 0 1", -177),
    ];
}
