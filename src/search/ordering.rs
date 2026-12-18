use super::quiets::{MAX_HISTORY, MAX_QUIET, QuietStats};
use super::see;
use crate::chess_move::{Move, MoveList};
use crate::position::Position;
use crate::types::PieceType;

/// Puts captures and promotions ahead of the quiet moves.
const TACTICAL: i32 = MAX_QUIET + 100;

/// Puts those that lose material behind everything else. Among them, the order
/// stays the same.
const LOSING: i32 = -MAX_HISTORY - 1_000;

/// The best move from an earlier visit comes before everything else.
const HASH_MOVE: i32 = TACTICAL + 1_000;

/// Only the order matters here, from pawn to king.
const VALUE: [i32; PieceType::COUNT] = [1, 2, 3, 4, 5, 6];

/// Hands out moves from most to least promising.
///
/// The better the first move, the more alpha-beta can skip. The best remaining
/// one is looked up only when it's needed, because the search often stops after
/// one or two. For the same reason, whether a capture loses material is only
/// worked out when its turn comes.
pub(super) struct OrderedMoves<'a> {
    position: &'a Position,
    moves: MoveList,
    scores: [i32; MoveList::CAPACITY],
    next: usize,
}

impl<'a> OrderedMoves<'a> {
    pub(super) fn new(
        position: &'a Position,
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
            position,
            moves,
            scores,
            next: 0,
        }
    }

    /// The moves handed out before the latest one.
    pub(super) fn earlier(&self) -> &[Move] {
        &self.moves[..self.next.saturating_sub(1)]
    }

    /// Whether the latest move was a capture or promotion that loses material.
    /// Then all the moves after it are, too.
    pub(super) fn is_losing(&self) -> bool {
        let latest = self.next.checked_sub(1);
        latest.is_some_and(|latest| self.scores[latest] < -MAX_HISTORY)
    }
}

impl Iterator for OrderedMoves<'_> {
    type Item = Move;

    fn next(&mut self) -> Option<Move> {
        loop {
            // on equal scores the later move wins, which is as good as any
            let best = (self.next..self.moves.len()).max_by_key(|&i| self.scores[i])?;
            let (mv, score) = (self.moves[best], self.scores[best]);
            let is_unchecked = (TACTICAL..HASH_MOVE).contains(&score);
            if is_unchecked && !see::gains_at_least(self.position, mv, 0) {
                self.scores[best] = score - TACTICAL + LOSING;
                continue;
            }
            self.moves.swap(self.next, best);
            self.scores.swap(self.next, best);
            self.next += 1;
            return Some(mv);
        }
    }
}

/// Most valuable victim first, and among those the least valuable attacker.
/// From `TACTICAL` to just below `HASH_MOVE`.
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
    fn losing_captures_come_last() {
        // the queen can take a protected pawn on d5 or a free one on a4
        let position = Position::from_fen("4k3/8/2p5/3p4/p7/8/8/3QK3 w - - 0 1").unwrap();
        let quiets = QuietStats::new();
        let mut moves = OrderedMoves::new(&position, position.legal_moves(), None, &quiets, 0);
        assert_eq!(moves.next().unwrap().to_string(), "d1a4");
        assert!(!moves.is_losing());
        let mut last = None;
        while let Some(mv) = moves.next() {
            assert_eq!(moves.is_losing(), mv.to_string() == "d1d5");
            last = Some(mv);
        }
        assert_eq!(last.unwrap().to_string(), "d1d5");
        // as the stored best move it still comes first
        let mut moves = OrderedMoves::new(&position, position.legal_moves(), last, &quiets, 0);
        assert_eq!(moves.next(), last);
        assert!(!moves.is_losing());
    }

    #[test]
    fn scores_keep_the_groups_apart() {
        // the highest and lowest tactical scores: a pawn takes a queen on the
        // last rank and promotes, and a king takes a pawn
        let highest = TACTICAL + 10 * (VALUE[4] + VALUE[4]) - VALUE[0];
        let lowest = TACTICAL + 10 * VALUE[0] - VALUE[5];
        assert!(TACTICAL > MAX_QUIET && lowest >= TACTICAL && highest < HASH_MOVE);
        assert!(highest - TACTICAL + LOSING < -MAX_HISTORY);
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
