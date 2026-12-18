use super::quiets::{MAX_QUIET, QuietStats};
use crate::chess_move::{Move, MoveList};
use crate::position::Position;
use crate::types::PieceType;

/// Puts every capture and promotion ahead of the quiet moves.
const TACTICAL: i32 = MAX_QUIET + 100;

/// The best move from an earlier visit comes before everything else.
const HASH_MOVE: i32 = TACTICAL + 1_000;

/// Only the order matters here, from pawn to king.
const VALUE: [i32; PieceType::COUNT] = [1, 2, 3, 4, 5, 6];

/// Hands out moves from most to least promising.
///
/// The better the first move, the more alpha-beta can skip. Each move is scored
/// once, and the best remaining one is looked up only when it's needed, because
/// the search often stops after one or two.
pub(super) struct OrderedMoves {
    moves: MoveList,
    scores: [i32; MoveList::CAPACITY],
    next: usize,
}

impl OrderedMoves {
    pub(super) fn new(
        position: &Position,
        moves: MoveList,
        hash_move: Option<Move>,
        quiets: &QuietStats,
        ply: u16,
    ) -> Self {
        let side = position.side_to_move();
        let mut scores = [0; MoveList::CAPACITY];
        for (score, &mv) in scores.iter_mut().zip(&moves) {
            *score = if Some(mv) == hash_move {
                HASH_MOVE
            } else if mv.is_tactical() {
                score_tactical(position, mv)
            } else {
                quiets.score(side, ply, mv)
            };
        }
        Self {
            moves,
            scores,
            next: 0,
        }
    }

    /// The moves handed out before the latest one.
    pub(super) fn earlier(&self) -> &[Move] {
        &self.moves[..self.next.saturating_sub(1)]
    }
}

impl Iterator for OrderedMoves {
    type Item = Move;

    fn next(&mut self) -> Option<Move> {
        // on equal scores the later move wins, which is as good as any
        let best = (self.next..self.moves.len()).max_by_key(|&i| self.scores[i])?;
        self.moves.swap(self.next, best);
        self.scores.swap(self.next, best);
        let mv = self.moves[self.next];
        self.next += 1;
        Some(mv)
    }
}

/// Most valuable victim first, and among those the least valuable attacker.
fn score_tactical(position: &Position, mv: Move) -> i32 {
    let value_on = |square| {
        let piece = position.piece_on(square);
        piece.map_or(0, |piece| VALUE[piece.kind().index()])
    };
    let victim = mv.captured_square().map_or(0, value_on);
    let promotion = mv.promotion().map_or(0, |kind| VALUE[kind.index()]);
    TACTICAL + 10 * (victim + promotion) - value_on(mv.from())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ordered(fen: &str) -> Vec<String> {
        let position = Position::from_fen(fen).unwrap();
        let quiets = QuietStats::new();
        OrderedMoves::new(&position, position.legal_moves(), None, &quiets, 0)
            .map(|mv| mv.to_string())
            .collect()
    }

    #[test]
    fn captures_by_victim_then_attacker() {
        // the queen on d5 can be taken by the pawn, knight and rook; the
        // rook also attacks the pawn on a4
        let moves = ordered("4k3/8/8/3q4/p2RP3/4N3/8/4K3 w - - 0 1");
        assert_eq!(moves[..4], ["e4d5", "e3d5", "d4d5", "d4a4"]);
    }

    #[test]
    fn hash_move_comes_first() {
        let position = Position::from_fen("4k3/8/8/3q4/4P3/8/8/4K3 w - - 0 1").unwrap();
        let moves = position.legal_moves();
        let quiet = *moves.iter().find(|mv| mv.to_string() == "e1f2").unwrap();
        let quiets = QuietStats::new();
        let mut ordered = OrderedMoves::new(&position, moves, Some(quiet), &quiets, 0);
        assert_eq!(ordered.next(), Some(quiet));
        assert_eq!(ordered.next().unwrap().to_string(), "e4d5");
        // a move that isn't legal here, from a hash collision, is ignored
        let moves = position.legal_moves();
        let mut ordered = OrderedMoves::new(&position, moves, Some(Move::NULL), &quiets, 0);
        assert_eq!(ordered.next().unwrap().to_string(), "e4d5");
    }

    #[test]
    fn full_order_is_hash_captures_killers_history() {
        let position = Position::from_fen("4k3/8/8/3q4/4P3/8/8/4K3 w - - 0 1").unwrap();
        let find = |text: &str| {
            let moves = position.legal_moves();
            *moves.iter().find(|mv| mv.to_string() == text).unwrap()
        };
        let side = position.side_to_move();
        let mut quiets = QuietStats::new();
        // e1f1 has a good history, e1e2 is a killer at ply 5, e4e5 did badly
        quiets.record(side, 0, 10, find("e1f1"), &[find("e4e5")]);
        quiets.record(side, 5, 1, find("e1e2"), &[]);

        let hash_move = Some(find("e1f2"));
        let order: Vec<String> =
            OrderedMoves::new(&position, position.legal_moves(), hash_move, &quiets, 5)
                .map(|mv| mv.to_string())
                .collect();
        assert_eq!(order, ["e1f2", "e4d5", "e1e2", "e1f1", "e4e5"]);
    }

    #[test]
    fn earlier_moves_leave_out_the_latest() {
        let position = Position::from_fen(Position::START_FEN).unwrap();
        let quiets = QuietStats::new();
        let mut moves = OrderedMoves::new(&position, position.legal_moves(), None, &quiets, 0);
        assert_eq!(moves.earlier(), []);
        let first = moves.next().unwrap();
        assert_eq!(moves.earlier(), []);
        let second = moves.next().unwrap();
        moves.next();
        assert_eq!(moves.earlier(), [first, second]);
    }

    #[test]
    fn promotions_come_before_quiet_moves() {
        let moves = ordered("1n2k3/P7/8/8/8/8/8/4K3 w - - 0 1");
        assert_eq!(moves[0], "a7b8q");
        assert!(moves[..8].iter().all(|mv| mv.starts_with("a7")));
    }

    #[test]
    fn en_passant_counts_as_capturing_a_pawn() {
        assert_eq!(ordered("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1")[0], "e5d6");
    }

    #[test]
    fn every_move_comes_out_once() {
        let fen = "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1";
        let mut moves = ordered(fen);
        assert_eq!(moves.len(), 48);
        moves.sort();
        moves.dedup();
        assert_eq!(moves.len(), 48);
    }
}
