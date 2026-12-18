//! Finding the best move by looking ahead.

mod evaluator;
mod ordering;
mod parallel;
mod pv;
mod quiets;
mod see;
mod time;
mod tt;
mod value;

pub(crate) use parallel::STACK_SIZE;
pub use parallel::SharedSearch;
pub use time::{Clock, SearchLimits};
pub use tt::TranspositionTable;
pub use value::mate_distance;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use crate::chess_move::Move;
use crate::eval::piece_value;
use crate::movegen::MoveKind;
use crate::nnue::Network;
use crate::position::{History, Position};
use crate::types::{Color, PieceType};
use evaluator::Evaluator;
use ordering::OrderedMoves;
use pv::PvTable;
use quiets::QuietStats;
use time::Timer;
use tt::Bound;
use value::{DRAW, INFINITY, mated_at};

/// The deepest the search can go, in half-moves from the root.
pub const MAX_PLY: u16 = 128;

/// From this depth on, a search expects about the same score as the one before.
const ASPIRATION_DEPTH: u16 = 4;
const ASPIRATION_WINDOW: i32 = 25;

/// Null-move pruning and late move reductions need some depth to reduce.
const PRUNING_DEPTH: u16 = 3;

/// The first few moves are never reduced.
const FULL_DEPTH_MOVES: u32 = 3;

/// Reverse futility pruning needs an advantage of this much per ply, and is used
/// up to this depth.
const REVERSE_FUTILITY_DEPTH: u16 = 6;
const REVERSE_FUTILITY_MARGIN: i32 = 80;

/// Futility and late move pruning: up to this depth, quiet moves are skipped if
/// the position is too bad for them to help, or if many moves have failed already.
const QUIET_PRUNING_DEPTH: u16 = 4;
const FUTILITY_BASE: i32 = 100;
const FUTILITY_MARGIN: i32 = 90;

/// What a capture may gain in position besides the captured piece.
const DELTA_MARGIN: i32 = 200;

/// With fewer pieces than this, a capture can turn a loss into a draw.
const DELTA_MIN_PIECES: u32 = 8;

/// The clock and the stop flag are looked at once per this many positions.
const CHECK_INTERVAL: u64 = 1024;

/// What a search found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchResult {
    /// `None` only if there are no legal moves.
    pub best_move: Option<Move>,
    /// For the side to move. See [`mate_distance`] for mate scores.
    pub score: i32,
    /// The deepest iteration that was finished.
    pub depth: u16,
    /// The furthest any line was followed, quiescence search included.
    pub selective_depth: u16,
    /// The number of positions visited.
    pub nodes: u64,
    pub time: Duration,
    /// How full the transposition table is, in permille.
    pub table_permille: usize,
    /// The expected continuation, starting with the best move.
    pub pv: Vec<Move>,
}

/// Close to the 50-move rule the same position can be a win or a draw, so
/// stored scores aren't trusted from this halfmove clock on.
const TABLE_HALFMOVE_LIMIT: u16 = 90;

/// How far a search has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// There is no move to play yet, so it can't stop.
    Starting,
    Running,
    /// The search is over. Every score from now on is meaningless, so nothing
    /// may be stored or compared any more, only the way back to the root.
    Stopped,
}

/// Everything one thread needs for a search.
pub struct Searcher<'a> {
    table: &'a TranspositionTable,
    history: History,
    nodes: u64,
    selective_depth: u16,
    max_nodes: u64,
    timer: Timer,
    /// Set from outside to end the search.
    stop: Arc<AtomicBool>,
    state: State,
    /// Where the other threads of the same search count their positions.
    helper_nodes: Option<Arc<AtomicU64>>,
    /// 0 for the main thread.
    helper_number: usize,
    pv: PvTable,
    quiets: QuietStats,
    evaluator: Evaluator,
    /// Whether null moves are allowed. Off while one is being double-checked.
    null_moves: bool,
    /// Whether to skip and shorten unpromising lines. Switched off only in
    /// tests, where the score has to be exact.
    selective: bool,
}

impl<'a> Searcher<'a> {
    /// `history` holds the positions of the game before the one to search, so
    /// that repetitions are recognised. `table` is kept between searches.
    #[must_use]
    pub fn new(table: &'a TranspositionTable, history: History) -> Self {
        Self {
            table,
            history,
            nodes: 0,
            selective_depth: 0,
            max_nodes: u64::MAX,
            timer: Timer::start(&SearchLimits::default()),
            stop: Arc::default(),
            state: State::Starting,
            helper_nodes: None,
            helper_number: 0,
            pv: PvTable::new(),
            quiets: QuietStats::new(),
            evaluator: Evaluator::new(None),
            null_moves: true,
            selective: true,
        }
    }

    /// Evaluates with `network`, or with the hand-written evaluation if there is
    /// none, which is also the default.
    #[must_use]
    pub fn with_network(mut self, network: Option<Arc<Network>>) -> Self {
        self.evaluator = Evaluator::new(network);
        self
    }

    /// Uses `stop` as the flag that ends the search from another thread.
    #[must_use]
    pub fn with_stop_flag(mut self, stop: Arc<AtomicBool>) -> Self {
        self.stop = stop;
        self
    }

    /// Adds the positions counted in `nodes` by helpers to the results.
    fn with_helpers(mut self, nodes: Arc<AtomicU64>) -> Self {
        self.helper_nodes = Some(nodes);
        self
    }

    /// Makes this one of the helpers, which count their positions in `nodes`.
    /// `number` starts at 1.
    fn into_helper(mut self, number: usize, nodes: Arc<AtomicU64>) -> Self {
        self.helper_number = number;
        self.helper_nodes = Some(nodes);
        self
    }

    fn is_stopped(&self) -> bool {
        self.state == State::Stopped
    }

    const fn is_helper(&self) -> bool {
        self.helper_number > 0
    }

    /// The positions visited by all threads so far.
    fn total_nodes(&self) -> u64 {
        let helpers = self.helper_nodes.as_ref().filter(|_| !self.is_helper());
        self.nodes + helpers.map_or(0, |nodes| nodes.load(Ordering::Relaxed))
    }

    /// Searches one ply deeper at a time until a limit is reached.
    ///
    /// If there is a legal move, there is always a `best_move`, however tight
    /// the limits are. It comes from the last depth that was finished.
    pub fn search(&mut self, position: &Position, limits: &SearchLimits) -> SearchResult {
        self.search_and_report(position, limits, |_| {})
    }

    /// Like [`Self::search`], and calls `report` after every finished depth.
    pub fn search_and_report(
        &mut self,
        position: &Position,
        limits: &SearchLimits,
        mut report: impl FnMut(&SearchResult),
    ) -> SearchResult {
        self.timer = Timer::start(limits);
        self.nodes = 0;
        self.selective_depth = 0;
        self.max_nodes = limits.nodes.unwrap_or(u64::MAX);
        self.state = State::Starting;
        self.null_moves = true;
        if !self.is_helper() {
            self.table.start_search();
        }

        let mut result = SearchResult {
            best_move: None,
            score: DRAW,
            depth: 0,
            selective_depth: 0,
            nodes: 0,
            time: Duration::ZERO,
            table_permille: 0,
            pv: Vec::new(),
        };
        let max_depth = limits.depth.unwrap_or(MAX_PLY).clamp(1, MAX_PLY);
        // with a clock running, don't think about a move that has to be played
        let is_forced = limits.clock.is_some() && position.legal_moves().len() == 1;

        // Every other helper is one depth ahead, so that they don't all do the
        // same at the same time.
        let first_depth = if self.helper_number % 2 == 1 { 2 } else { 1 };
        for depth in first_depth..=max_depth {
            let score = self.search_root(position, depth, result.score);
            if self.is_stopped() {
                break;
            }
            result.score = score;
            result.depth = depth;
            result.pv = self.pv.root().to_vec();
            result.best_move = result.pv.first().copied();
            result.selective_depth = self.selective_depth;
            result.nodes = self.total_nodes();
            result.time = self.timer.elapsed();
            result.table_permille = self.table.permille_used();
            report(&result);
            self.timer.update(result.best_move, score);
            self.state = State::Running;
            let is_game_over = result.best_move.is_none();
            if is_game_over || is_forced || self.timer.is_soft_limit_reached() {
                break;
            }
        }
        result.nodes = self.total_nodes();
        result.time = self.timer.elapsed();
        result
    }

    /// Counts a position, and finds out whether the search has to stop.
    fn enter_node(&mut self, ply: u16) {
        self.nodes += 1;
        self.selective_depth = self.selective_depth.max(ply);
        if self.is_helper()
            && self.nodes.is_multiple_of(CHECK_INTERVAL)
            && let Some(nodes) = &self.helper_nodes
        {
            nodes.fetch_add(CHECK_INTERVAL, Ordering::Relaxed);
        }
        if self.state == State::Starting {
            return;
        }
        let is_time_up = || self.stop.load(Ordering::Relaxed) || self.timer.is_hard_limit_reached();
        if self.nodes >= self.max_nodes
            || (self.nodes.is_multiple_of(CHECK_INTERVAL) && is_time_up())
        {
            self.state = State::Stopped;
        }
    }

    /// Searches one depth, starting with a narrow window around the score of
    /// the previous depth. A narrow window cuts off more, but if the score turns
    /// out to lie outside it, the same depth has to be searched again.
    fn search_root(&mut self, position: &Position, depth: u16, previous: i32) -> i32 {
        let mut margin = ASPIRATION_WINDOW;
        let (mut alpha, mut beta) = (-INFINITY, INFINITY);
        if depth >= ASPIRATION_DEPTH && mate_distance(previous).is_none() {
            alpha = previous - margin;
            beta = previous + margin;
        }
        loop {
            let score = self.negamax(position, depth, 0, alpha, beta, false);
            if self.is_stopped() {
                return score;
            }
            margin *= 4;
            if score <= alpha && alpha > -INFINITY {
                alpha = (score - margin).max(-INFINITY);
            } else if score >= beta && beta < INFINITY {
                beta = (score + margin).min(INFINITY);
            } else {
                return score;
            }
        }
    }

    /// The score of `position` for the side to move, looking `depth` plies ahead.
    ///
    /// Only scores between `alpha` and `beta` are exact. The caller already has
    /// something worth `alpha`, and the opponent won't allow more than `beta`,
    /// so anything outside is only a bound.
    ///
    /// `may_pass` allows null-move pruning. It is off right after a null move.
    fn negamax(
        &mut self,
        position: &Position,
        mut depth: u16,
        ply: u16,
        mut alpha: i32,
        beta: i32,
        may_pass: bool,
    ) -> i32 {
        let in_check = position.in_check();
        if in_check && self.selective {
            depth += 1; // never stop looking while the king is under attack
        }
        if depth == 0 || ply >= MAX_PLY {
            return self.quiescence(position, ply, alpha, beta);
        }
        self.enter_node(ply);
        self.pv.clear(ply);
        if self.is_stopped() {
            return DRAW;
        }

        let entry = self.table.get(position.hash());
        // not at the root, because a move is needed there anyway
        if ply > 0 {
            if self.is_draw(position) {
                return DRAW;
            }
            if position.halfmove() < TABLE_HALFMOVE_LIMIT
                && let Some(score) = entry.and_then(|e| e.cutoff(depth, ply, alpha, beta))
            {
                return score;
            }
        }

        // With a window this narrow, the question is only "better or not?". Then
        // the evaluation alone can often tell that a line isn't worth searching.
        let is_narrow = beta - alpha == 1;
        let static_score =
            (self.selective && is_narrow && !in_check).then(|| self.evaluator.evaluate(position));
        if let Some(static_score) = static_score
            && let Some(score) =
                self.prune_by_score(position, depth, ply, beta, static_score, may_pass)
        {
            return score;
        }
        if self.is_stopped() {
            return DRAW;
        }

        let moves = position.legal_moves();
        if moves.is_empty() {
            return if in_check { mated_at(ply) } else { DRAW };
        }

        let hash_move = entry.and_then(tt::Entry::best_move);
        let original_alpha = alpha;
        let mut best_move = None;
        let mut best = -INFINITY;
        let mut tried = 0;
        self.history.push(position);
        let mut moves = OrderedMoves::new(position, moves, hash_move, &self.quiets, ply);
        while let Some(mv) = moves.next() {
            let next = position.make_move(mv);
            tried += 1;
            let calm = !in_check && !next.in_check() && !mv.is_tactical();
            // Something has to be searched first, and it must not lose by force:
            // any move could be the way out then.
            if calm
                && tried > 1
                && best > -INFINITY
                && mate_distance(best).is_none_or(|moves| moves > 0)
                && static_score.is_some_and(|score| is_quiet_hopeless(depth, tried, score, alpha))
            {
                continue;
            }
            let score = if tried == 1 {
                -self.negamax(&next, depth - 1, ply + 1, -beta, -alpha, true)
            } else {
                let reduction = if calm {
                    self.late_move_reduction(depth, tried, is_narrow)
                } else {
                    0
                };
                self.search_later_move(&next, depth, reduction, ply, alpha, beta)
            };
            if self.is_stopped() {
                break;
            }
            best = best.max(score);
            if score > alpha {
                alpha = score;
                best_move = Some(mv);
                self.pv.update(ply, mv);
                if alpha >= beta {
                    // the opponent has something better earlier on
                    if !mv.is_tactical() {
                        let side = position.side_to_move();
                        self.quiets.record(side, ply, depth, mv, moves.earlier());
                    }
                    break;
                }
            }
        }
        self.history.pop();
        if self.is_stopped() {
            return DRAW;
        }

        let bound = if best >= beta {
            Bound::Lower
        } else if best > original_alpha {
            Bound::Exact
        } else {
            Bound::Upper
        };
        self.table
            .store(position.hash(), depth, ply, best, bound, best_move);
        best
    }

    /// Tries to show without searching every move that `position` is worth at
    /// least `beta`, because it already looks good enough.
    fn prune_by_score(
        &mut self,
        position: &Position,
        depth: u16,
        ply: u16,
        beta: i32,
        static_score: i32,
        may_pass: bool,
    ) -> Option<i32> {
        if static_score < beta || mate_distance(beta).is_some() {
            return None;
        }
        // Reverse futility pruning: so far ahead that the opponent can't catch up
        // in the few moves that are left.
        let margin = REVERSE_FUTILITY_MARGIN * i32::from(depth);
        if depth <= REVERSE_FUTILITY_DEPTH && static_score - margin >= beta {
            return Some(static_score);
        }
        if may_pass {
            self.try_null_move(position, depth, ply, beta)
        } else {
            None
        }
    }

    /// Principal variation search: the first move is probably the best, so for
    /// the others it's enough to show cheaply that they are no better. Only a
    /// move that surprises is searched properly.
    fn search_later_move(
        &mut self,
        next: &Position,
        depth: u16,
        reduction: u16,
        ply: u16,
        alpha: i32,
        beta: i32,
    ) -> i32 {
        let full = depth - 1;
        let reduced = full.saturating_sub(reduction).max(1).min(full);
        let mut score = -self.negamax(next, reduced, ply + 1, -alpha - 1, -alpha, true);
        if self.is_stopped() {
            return DRAW;
        }
        if score > alpha && reduced < full {
            score = -self.negamax(next, full, ply + 1, -alpha - 1, -alpha, true);
        }
        if score > alpha && score < beta {
            score = -self.negamax(next, full, ply + 1, -beta, -alpha, true);
        }
        score
    }

    /// How many plies less to search a quiet move that comes late in the order.
    /// Grows slowly with both the depth and the number of moves tried.
    fn late_move_reduction(&self, depth: u16, tried: u32, is_narrow: bool) -> u16 {
        if !self.selective || depth < PRUNING_DEPTH || tried <= FULL_DEPTH_MOVES {
            return 0;
        }
        let reduction = 1 + depth.ilog2() * tried.ilog2() / 5;
        // be more careful on the line that will be reported
        let reduction = reduction - u32::from(!is_narrow);
        u16::try_from(reduction).unwrap_or(0)
    }

    /// Null-move pruning: if passing the turn still leaves us above `beta`, a
    /// real move surely does too, so a shallow search is enough.
    ///
    /// That's wrong in zugzwang, where every move makes things worse. It mostly
    /// happens with few pieces left. So with only one, a normal search without any
    /// null moves has to confirm the result, and with none it isn't tried at all.
    ///
    /// The caller has checked that the position looks good enough.
    fn try_null_move(
        &mut self,
        position: &Position,
        depth: u16,
        ply: u16,
        beta: i32,
    ) -> Option<i32> {
        let pieces = count_pieces(position);
        if !self.null_moves || depth < PRUNING_DEPTH || pieces == 0 {
            return None;
        }
        let reduced = depth.saturating_sub(3 + depth / 4);
        self.history.push(position);
        let next = position.make_null_move();
        let score = -self.negamax(&next, reduced, ply + 1, -beta, -beta + 1, false);
        self.history.pop();
        if self.is_stopped() || score < beta {
            return None;
        }
        if pieces == 1 {
            self.null_moves = false;
            let confirmed = self.negamax(position, reduced.max(1), ply, beta - 1, beta, false);
            self.null_moves = true;
            if self.is_stopped() || confirmed < beta {
                return None;
            }
        }
        // a mate found after passing isn't a real one
        Some(if mate_distance(score).is_some() {
            beta
        } else {
            score
        })
    }

    /// Follows captures and promotions until the position is calm, so that no
    /// line is judged halfway through a trade.
    ///
    /// In check every move is tried instead, because evaluating a position with
    /// the king under attack says little.
    fn quiescence(&mut self, position: &Position, ply: u16, mut alpha: i32, beta: i32) -> i32 {
        self.enter_node(ply);
        self.pv.clear(ply);
        if self.is_stopped() {
            return DRAW;
        }

        let in_check = position.in_check();
        let moves = if in_check {
            position.legal_moves()
        } else {
            position.generate(MoveKind::Tactical)
        };
        if in_check && moves.is_empty() {
            return mated_at(ply);
        }
        if self.is_draw(position) {
            return DRAW;
        }
        if ply >= MAX_PLY {
            return self.evaluator.evaluate(position);
        }

        let mut best = -INFINITY;
        if !in_check {
            // "Standing pat": nobody has to capture, so the score is at least
            // what the position is worth as it stands.
            best = self.evaluator.evaluate(position);
            if best >= beta {
                return best;
            }
            alpha = alpha.max(best);
        }

        // Delta pruning: skip captures that can't even come close to `alpha`.
        let stand_pat = best;
        let may_skip =
            self.selective && !in_check && position.occupied().count() >= DELTA_MIN_PIECES;

        self.history.push(position);
        let mut moves = OrderedMoves::new(position, moves, None, &self.quiets, ply);
        while let Some(mv) = moves.next() {
            // A capture that loses material is no better than standing pat, and
            // there are only more of them to come.
            if self.selective && !in_check && moves.is_losing() {
                break;
            }
            if may_skip && mv.promotion().is_none() {
                let captured = mv.captured_square().and_then(|s| position.piece_on(s));
                let gain = captured.map_or(0, |piece| piece_value(piece.kind()));
                let optimistic = stand_pat + gain + DELTA_MARGIN;
                if optimistic <= alpha {
                    best = best.max(optimistic);
                    continue;
                }
            }
            let score = -self.quiescence(&position.make_move(mv), ply + 1, -beta, -alpha);
            if self.is_stopped() {
                break;
            }
            best = best.max(score);
            if score > alpha {
                alpha = score;
                self.pv.update(ply, mv);
                if alpha >= beta {
                    break;
                }
            }
        }
        self.history.pop();
        best
    }

    /// Draws by repetition, the 50-move rule or too few pieces.
    ///
    /// One repetition is enough here: if it can happen once, it can happen again.
    fn is_draw(&self, position: &Position) -> bool {
        // a mate on the 100th half-move still counts
        let is_mate = || position.in_check() && position.legal_moves().is_empty();
        (position.halfmove() >= 100 && !is_mate())
            || self.history.repetitions(position) > 0
            || is_insufficient_material(position)
    }
}

/// The number of pieces the side to move has besides its king and pawns.
fn count_pieces(position: &Position) -> u32 {
    let us = position.side_to_move();
    let pawns = position.pieces(us, PieceType::Pawn);
    position.color(us).count() - pawns.count() - 1
}

/// Whether a quiet move isn't worth searching at this depth.
///
/// Either the position is so much worse than `alpha` that a quiet move can't make
/// up for it, or so many moves have failed that the rest, which are less
/// promising, probably fail as well.
fn is_quiet_hopeless(depth: u16, tried: u32, static_score: i32, alpha: i32) -> bool {
    let hope = FUTILITY_BASE + FUTILITY_MARGIN * i32::from(depth);
    let enough_moves = 3 + u32::from(depth) * u32::from(depth);
    depth <= QUIET_PRUNING_DEPTH && (static_score + hope <= alpha || tried > enough_moves)
}

/// Whether neither side can ever give mate: two kings with at most one knight
/// or bishop.
fn is_insufficient_material(position: &Position) -> bool {
    let count = |kind| {
        let of = |color| position.pieces(color, kind).count();
        of(Color::White) + of(Color::Black)
    };
    position.occupied().count() <= 3
        && [PieceType::Pawn, PieceType::Rook, PieceType::Queen]
            .into_iter()
            .all(|kind| count(kind) == 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eval::evaluate;
    use crate::nnue::tests::random_network;

    const POSITIONS: [&str; 6] = [
        Position::START_FEN,
        "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
        "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
        "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1",
        "rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8",
        "8/8/8/8/8/6k1/4q3/7K b - - 96 90", // mates and 50-move draws
    ];

    fn parse(fen: &str) -> Position {
        Position::from_fen(fen).unwrap_or_else(|error| panic!("{fen}: {error}"))
    }

    fn search(fen: &str, depth: u16) -> SearchResult {
        let table = TranspositionTable::new(1);
        Searcher::new(&table, History::new()).search(&parse(fen), &SearchLimits::depth(depth))
    }

    /// A search that skips nothing, so its score is exact.
    fn exact_search(fen: &str, depth: u16) -> SearchResult {
        let table = TranspositionTable::new(1);
        let mut searcher = Searcher::new(&table, History::new());
        searcher.selective = false;
        searcher.search(&parse(fen), &SearchLimits::depth(depth))
    }

    /// The same search without any shortcuts: every line is looked at. Only
    /// the quiescence search at the end is shared, with nothing cut off.
    fn minimax(searcher: &mut Searcher, position: &Position, depth: u16, ply: u16) -> i32 {
        if depth == 0 {
            return searcher.quiescence(position, ply, -INFINITY, INFINITY);
        }
        let moves = position.legal_moves();
        if moves.is_empty() {
            return if position.in_check() {
                mated_at(ply)
            } else {
                DRAW
            };
        }
        if ply > 0 && searcher.is_draw(position) {
            return DRAW;
        }
        searcher.history.push(position);
        let best = moves
            .iter()
            .map(|&mv| -minimax(searcher, &position.make_move(mv), depth - 1, ply + 1))
            .max();
        searcher.history.pop();
        best.unwrap()
    }

    #[test]
    fn alpha_beta_gives_the_same_score_as_minimax() {
        // minimax is very slow with many captures, so busy positions get less depth
        for (fen, max_depth) in [
            (POSITIONS[0], 2),
            (POSITIONS[1], 1),
            (POSITIONS[2], 3),
            (POSITIONS[3], 1),
            (POSITIONS[4], 1),
            (POSITIONS[5], 3),
            ("3rk3/8/2p5/3p4/8/2N5/3R4/4K3 w - - 0 1", 3),
        ] {
            for depth in 1..=max_depth {
                let table = TranspositionTable::new(1);
                let mut searcher = Searcher::new(&table, History::new());
                searcher.selective = false;
                let expected = minimax(&mut searcher, &parse(fen), depth, 0);
                let score = exact_search(fen, depth).score;
                assert_eq!(score, expected, "{fen} depth {depth}");
            }
        }
    }

    #[test]
    fn pv_is_legal_and_leads_to_the_score() {
        for fen in POSITIONS {
            let result = search(fen, 3);
            assert_eq!(result.best_move, result.pv.first().copied());
            let mut position = parse(fen);
            for &mv in &result.pv {
                assert!(position.legal_moves().contains(&mv), "{fen}: {mv:?}");
                position = position.make_move(mv);
            }
            // the line ends in the calm position that the score comes from
            if result.score != DRAW && mate_distance(result.score).is_none() {
                let score = if position.side_to_move() == parse(fen).side_to_move() {
                    evaluate(&position)
                } else {
                    -evaluate(&position)
                };
                assert_eq!(result.score, score, "{fen}");
            }
        }
    }

    #[test]
    fn finds_mate_in_one() {
        let result = search("6k1/5ppp/8/8/8/8/8/R3K3 w - - 0 1", 2);
        assert_eq!(result.best_move.unwrap().to_string(), "a1a8");
        assert_eq!(mate_distance(result.score), Some(1));
        assert_eq!(result.pv.len(), 1);
    }

    #[test]
    fn finds_mate_in_two() {
        // Paul Morphy's problem: the quiet rook sacrifice on a6
        let result = search("kbK5/pp6/1P6/8/8/8/8/R7 w - - 0 1", 4);
        assert_eq!(result.best_move.unwrap().to_string(), "a1a6");
        assert_eq!(mate_distance(result.score), Some(2));
        assert_eq!(result.pv.len(), 3);
        // seen from the other side, one move later
        let result = search("kbK5/pp6/RP6/8/8/8/8/8 b - - 1 1", 3);
        assert_eq!(mate_distance(result.score), Some(-1));
    }

    #[test]
    fn finished_games_have_no_best_move() {
        let mated = search("R5k1/5ppp/8/8/8/8/8/K7 b - - 0 1", 3);
        assert_eq!(mated.best_move, None);
        assert_eq!(mate_distance(mated.score), Some(0));
        let stalemated = search("7k/5Q2/8/8/8/8/8/K7 b - - 0 1", 3);
        assert_eq!((stalemated.best_move, stalemated.score), (None, DRAW));
    }

    #[test]
    fn fifty_move_rule() {
        // a rook up, but the next move ends the game
        let result = search("4k3/8/8/8/8/8/8/R3K3 w - - 99 80", 2);
        assert_eq!(result.score, DRAW);
        assert!(result.best_move.is_some());
        // mate on that very move still wins
        let result = search("6k1/5ppp/8/8/8/8/8/R3K3 w - - 99 80", 2);
        assert_eq!(mate_distance(result.score), Some(1));
    }

    #[test]
    fn losing_side_takes_a_repetition() {
        let mut position = parse("7k/8/8/8/8/8/R7/K7 w - - 0 1");
        let mut history = History::new();
        for text in ["a2b2", "h8g8", "b2a2"] {
            let moves = position.legal_moves();
            let mv = *moves.iter().find(|mv| mv.to_string() == text).unwrap();
            history.push(&position);
            position = position.make_move(mv);
        }
        // going back to h8 repeats the first position
        let table = TranspositionTable::new(1);
        let result = Searcher::new(&table, history).search(&position, &SearchLimits::depth(3));
        assert_eq!(result.best_move.unwrap().to_string(), "g8h8");
        assert_eq!(result.score, DRAW);
        // without the history, Black is simply losing
        let table = TranspositionTable::new(1);
        let result =
            Searcher::new(&table, History::new()).search(&position, &SearchLimits::depth(3));
        assert!(result.score < -300, "{}", result.score);
    }

    #[test]
    fn insufficient_material() {
        for (fen, expected) in [
            ("4k3/8/8/8/8/8/8/4K3 w - - 0 1", true),
            ("4k3/8/8/8/8/8/8/4KN2 w - - 0 1", true),
            ("4kb2/8/8/8/8/8/8/4K3 w - - 0 1", true),
            ("4kb2/8/8/8/8/8/8/4KB2 w - - 0 1", false),
            ("4k3/8/8/8/8/8/4P3/4K3 w - - 0 1", false),
            ("4k3/8/8/8/8/8/8/4KR2 w - - 0 1", false),
            ("4kq2/8/8/8/8/8/8/K7 w - - 0 1", false),
        ] {
            assert_eq!(is_insufficient_material(&parse(fen)), expected, "{fen}");
        }
    }

    #[test]
    fn second_search_profits_from_the_first() {
        let position = parse(POSITIONS[2]);
        let table = TranspositionTable::new(1);
        let first =
            Searcher::new(&table, History::new()).search(&position, &SearchLimits::depth(4));
        let second =
            Searcher::new(&table, History::new()).search(&position, &SearchLimits::depth(4));
        assert_eq!(second.best_move, first.best_move);
        assert!(
            second.nodes * 2 < first.nodes,
            "{} then {}",
            first.nodes,
            second.nodes
        );
    }

    #[test]
    fn table_makes_locked_endgames_cheap() {
        // Fine #70: only the kings can move, so there are few positions but
        // countless ways to reach them. Without a table, depth 13 alone takes
        // 1.5 million nodes.
        let table = TranspositionTable::new(16);
        let position = parse("8/k7/3p4/p2P1p2/P2P1P2/8/8/K7 w - - 0 1");
        let result =
            Searcher::new(&table, History::new()).search(&position, &SearchLimits::depth(18));
        assert!(result.nodes < 500_000, "{}", result.nodes);
    }

    // ---------- pruning ----------

    #[test]
    fn aspiration_windows_do_not_change_the_score() {
        // Deeper than this, the table can answer with the result of a deeper
        // search, and which one it finds depends on the windows.
        let depth = ASPIRATION_DEPTH;
        for fen in [
            Position::START_FEN,
            POSITIONS[2],
            POSITIONS[5],
            "4k3/8/8/3p4/8/8/3P4/4K3 w - - 0 1",
            "8/5k2/8/8/P7/8/8/K7 w - - 0 1",
        ] {
            let table = TranspositionTable::new(1);
            let mut searcher = Searcher::new(&table, History::new());
            searcher.selective = false;
            let expected = searcher.negamax(&parse(fen), depth, 0, -INFINITY, INFINITY, false);
            for wrong_guess in [expected, expected - 300, expected + 300] {
                let table = TranspositionTable::new(1);
                let mut searcher = Searcher::new(&table, History::new());
                searcher.selective = false;
                let score = searcher.search_root(&parse(fen), depth, wrong_guess);
                assert_eq!(score, expected, "{fen} from {wrong_guess}");
                assert_ne!(searcher.pv.root(), []);
            }
        }
    }

    #[test]
    fn pruning_saves_most_of_the_work() {
        let exact = exact_search(Position::START_FEN, 6);
        let pruned = search(Position::START_FEN, 6);
        assert!(
            pruned.nodes * 2 < exact.nodes,
            "{} and {}",
            pruned.nodes,
            exact.nodes
        );
    }

    #[test]
    fn solves_tactical_puzzles() {
        // from the "Win at Chess" collection, plus a well-known mate in three
        for (fen, expected) in [
            (
                "r1bq2rk/pp3pbp/2p1p1pQ/7P/3P4/2PB1N2/PP3PPR/2KR4 w - - 0 1",
                "h6h7",
            ),
            ("5k2/6pp/p1qN4/1p1p4/3P4/2PKP2Q/PP3r2/3R4 b - - 0 1", "c6c4"),
            (
                "rnbqkb1r/pppp1ppp/8/4P3/6n1/7P/PPPNPPP1/R1BQKBNR b KQkq - 0 1",
                "g4e3",
            ),
            (
                "r4q1k/p2bR1rp/2p2Q1N/5p2/5p2/2P5/PP3PPP/R5K1 w - - 0 1",
                "e7f7",
            ),
            (
                "3q1rk1/p4pp1/2pb3p/3p4/6Pr/1PNQ4/P1PB1PP1/4RRK1 b - - 0 1",
                "d6h2",
            ),
            (
                "2br2k1/2q3rn/p2NppQ1/2p1P3/Pp5R/4P3/1P3PPP/3R2K1 w - - 0 1",
                "h4h7",
            ),
            ("r5rk/5p1p/5R2/4B3/8/8/7P/7K w - - 0 1", "f6a6"),
        ] {
            let result = search(fen, 6);
            assert_eq!(result.best_move.unwrap().to_string(), expected, "{fen}");
        }
    }

    #[test]
    #[ignore = "slow: run with --release"]
    fn null_move_is_not_fooled_by_zugzwang() {
        // After Rf1 every black move loses. Passing would save Black, so a null
        // move makes the winning move look bad. Black has a single piece left,
        // which is why its null moves have to be confirmed.
        let table = TranspositionTable::new(16);
        let position = parse("8/8/p1p5/1p5p/1P5p/8/PPP2K1p/4R1rk w - - 0 1");
        let limits = SearchLimits {
            nodes: Some(4_000_000),
            ..SearchLimits::depth(24)
        };
        let result = Searcher::new(&table, History::new()).search(&position, &limits);
        assert_eq!(result.best_move.unwrap().to_string(), "e1f1");
    }

    #[test]
    fn counting_pieces() {
        for (fen, expected) in [
            ("4k3/pppp4/8/8/8/8/PPPP4/4K3 w - - 0 1", 0),
            ("4k3/pppp4/8/8/8/8/PPPP4/R3K3 w - - 0 1", 1),
            ("4k3/pppp4/8/8/8/8/PPPP4/RN2K3 w - - 0 1", 2),
            // only the side to move counts
            ("4k3/pppp4/8/8/8/8/PPPP4/RN2K3 b - - 0 1", 0),
        ] {
            assert_eq!(count_pieces(&parse(fen)), expected, "{fen}");
        }
    }

    #[test]
    fn quiet_moves_are_skipped_only_without_hope() {
        // equal or better: nothing is skipped until many moves have failed
        assert!(!is_quiet_hopeless(1, 4, 0, 0));
        assert!(is_quiet_hopeless(1, 5, 0, 0));
        assert!(!is_quiet_hopeless(3, 12, 0, 0));
        assert!(is_quiet_hopeless(3, 13, 0, 0));
        // far behind: at once, but with more patience at higher depth
        assert!(is_quiet_hopeless(1, 2, -190, 0));
        assert!(!is_quiet_hopeless(1, 2, -189, 0));
        assert!(!is_quiet_hopeless(2, 2, -190, 0));
        // never in deep searches
        assert!(!is_quiet_hopeless(QUIET_PRUNING_DEPTH + 1, 200, -5_000, 0));
    }

    #[test]
    fn late_move_reductions_grow_slowly() {
        let table = TranspositionTable::new(1);
        let searcher = Searcher::new(&table, History::new());
        let reduction = |depth, tried| searcher.late_move_reduction(depth, tried, true);
        // shallow searches and the first moves are left alone
        assert_eq!((reduction(2, 30), reduction(10, 3)), (0, 0));
        assert_eq!((reduction(3, 4), reduction(8, 16)), (1, 3));
        for depth in PRUNING_DEPTH..MAX_PLY {
            for tried in 4..218 {
                let here = reduction(depth, tried);
                assert!(here <= reduction(depth + 1, tried));
                assert!(here <= reduction(depth, tried + 1));
                // one less on the main line
                let careful = searcher.late_move_reduction(depth, tried, false);
                assert_eq!(careful, here - 1);
            }
        }
    }

    // ---------- evaluation ----------

    #[test]
    fn network_replaces_the_evaluation() {
        let network = Some(Arc::new(random_network()));
        let run = |network| {
            let table = TranspositionTable::new(1);
            Searcher::new(&table, History::new())
                .with_network(network)
                .search(&parse(POSITIONS[1]), &SearchLimits::depth(3))
        };
        let with_network = run(network.clone());
        assert_ne!(with_network.score, run(None).score);
        assert_eq!(with_network.score, run(network).score);
        // rules come before any evaluation
        let table = TranspositionTable::new(1);
        let result = Searcher::new(&table, History::new())
            .with_network(Some(Arc::new(random_network())))
            .search(
                &parse("6k1/5ppp/8/8/8/8/8/R3K3 w - - 0 1"),
                &SearchLimits::depth(3),
            );
        assert_eq!(mate_distance(result.score), Some(1));
    }

    // ---------- limits ----------

    fn limited(fen: &str, limits: &SearchLimits) -> SearchResult {
        let table = TranspositionTable::new(1);
        Searcher::new(&table, History::new()).search(&parse(fen), limits)
    }

    #[test]
    fn node_limit_is_exact() {
        // the first depth always finishes, and takes about 1,500 here
        for nodes in [2_000, 5_000, 20_001] {
            let limits = SearchLimits {
                nodes: Some(nodes),
                ..SearchLimits::default()
            };
            let result = limited(POSITIONS[1], &limits);
            assert_eq!(result.nodes, nodes);
            assert!(result.best_move.is_some());
        }
    }

    #[test]
    fn stopped_search_reports_the_last_finished_depth() {
        for fen in POSITIONS {
            for nodes in [2_000, 7_777, 30_000] {
                let limits = SearchLimits {
                    nodes: Some(nodes),
                    ..SearchLimits::default()
                };
                let stopped = limited(fen, &limits);
                let finished = search(fen, stopped.depth);
                assert_eq!(stopped.score, finished.score, "{fen} {nodes}");
                assert_eq!(stopped.pv, finished.pv, "{fen} {nodes}");
            }
        }
    }

    #[test]
    fn stopping_leaves_no_trace() {
        // neither in the history nor in later searches with the same table
        let mut history = History::new();
        history.push(&parse(Position::START_FEN));
        let table = TranspositionTable::new(1);
        let mut searcher = Searcher::new(&table, history.clone());
        let position = parse("kbK5/pp6/1P6/8/8/8/8/R7 w - - 0 1");
        for nodes in 1..300 {
            let limits = SearchLimits {
                nodes: Some(nodes),
                ..SearchLimits::default()
            };
            searcher.search(&position, &limits);
            assert_eq!(searcher.history, history, "after {nodes} nodes");
        }
        let result = searcher.search(&position, &SearchLimits::depth(4));
        assert_eq!(mate_distance(result.score), Some(2));
    }

    #[test]
    fn there_is_always_a_move() {
        // the flag is already set, and there is no time at all
        let limits = SearchLimits {
            nodes: Some(0),
            move_time: Some(Duration::ZERO),
            ..SearchLimits::default()
        };
        for fen in POSITIONS {
            let table = TranspositionTable::new(1);
            let stop = Arc::new(AtomicBool::new(true));
            let result = Searcher::new(&table, History::new())
                .with_stop_flag(stop)
                .search(&parse(fen), &limits);
            let mv = result.best_move.unwrap();
            assert!(parse(fen).legal_moves().contains(&mv), "{fen}");
        }
    }

    #[test]
    fn reports_every_depth_once() {
        let table = TranspositionTable::new(1);
        let mut reports = Vec::new();
        let result = Searcher::new(&table, History::new()).search_and_report(
            &parse(POSITIONS[2]),
            &SearchLimits::depth(5),
            |report| reports.push(report.clone()),
        );
        let depths: Vec<u16> = reports.iter().map(|report| report.depth).collect();
        assert_eq!(depths, [1, 2, 3, 4, 5]);
        assert!(reports.windows(2).all(|pair| pair[0].nodes < pair[1].nodes));
        assert_eq!(reports[4].pv, result.pv);
        assert!(result.selective_depth >= 5);
    }

    #[test]
    fn stop_flag_ends_an_endless_search() {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let search = std::thread::spawn(move || {
            let table = TranspositionTable::new(1);
            Searcher::new(&table, History::new())
                .with_stop_flag(flag)
                .search(&parse(POSITIONS[1]), &SearchLimits::default())
        });
        std::thread::sleep(Duration::from_millis(100));
        assert!(!search.is_finished());
        stop.store(true, Ordering::Relaxed);
        // joining would hang if the flag were ignored
        let result = search.join().unwrap();
        assert!(result.best_move.is_some() && result.depth > 1);
    }

    #[test]
    fn move_time_is_respected() {
        let limits = SearchLimits {
            move_time: Some(Duration::from_millis(200)),
            ..SearchLimits::default()
        };
        let time = limited(POSITIONS[1], &limits).time;
        // generous at the top, for a busy machine
        let range = Duration::from_millis(150)..Duration::from_millis(600);
        assert!(range.contains(&time), "{time:?}");
    }

    #[test]
    fn forced_moves_are_played_at_once() {
        let clock = Clock {
            remaining: Duration::from_secs(600),
            increment: Duration::ZERO,
            moves_to_go: None,
        };
        let limits = SearchLimits {
            clock: Some(clock),
            ..SearchLimits::default()
        };
        // the king's only move
        let result = limited("7k/8/8/8/8/8/r7/1r5K w - - 0 1", &limits);
        assert_eq!(result.best_move, None); // mate, nothing to think about
        let result = limited("k7/8/8/8/8/8/r7/7K w - - 0 1", &limits);
        assert_eq!(result.best_move.unwrap().to_string(), "h1g1");
        assert_eq!(result.depth, 1);
    }

    // ---------- quiescence ----------

    fn quiesce(fen: &str) -> i32 {
        let table = TranspositionTable::new(1);
        let mut searcher = Searcher::new(&table, History::new());
        searcher.selective = false;
        searcher.quiescence(&parse(fen), 0, -INFINITY, INFINITY)
    }

    /// Quiescence without any shortcuts.
    fn quiet_minimax(position: &Position, ply: u16) -> i32 {
        let in_check = position.in_check();
        let (moves, stand_pat) = if in_check {
            (position.legal_moves(), mated_at(ply))
        } else {
            (position.generate(MoveKind::Tactical), evaluate(position))
        };
        moves
            .iter()
            .map(|&mv| -quiet_minimax(&position.make_move(mv), ply + 1))
            .fold(stand_pat, i32::max)
    }

    #[test]
    fn quiescence_gives_the_same_score_as_minimax() {
        for fen in [
            Position::START_FEN,
            "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
            // a trade on d5 with two attackers and two defenders
            "3rk3/8/2p5/3p4/8/2N5/3R4/4K3 w - - 0 1",
            // a promotion that can be answered by a capture
            "1n2k3/P7/8/8/8/8/8/R3K3 w - - 0 1",
            // in check, with captures and king moves to choose from
            "4k3/8/8/8/8/3n4/2P5/4K2r w - - 0 1",
        ] {
            assert_eq!(quiesce(fen), quiet_minimax(&parse(fen), 0), "{fen}");
        }
    }

    #[test]
    fn calm_positions_are_just_evaluated() {
        for fen in [Position::START_FEN, "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1"] {
            assert_eq!(quiesce(fen), evaluate(&parse(fen)));
        }
    }

    #[test]
    fn bad_captures_are_not_forced() {
        // the queen can only take a protected pawn, so White leaves it alone
        let fen = "4k3/8/2p5/3p4/8/8/8/3QK3 w - - 0 1";
        assert_eq!(quiesce(fen), evaluate(&parse(fen)));
        // without the defender it wins a pawn
        let fen = "4k3/8/8/3p4/8/8/8/3QK3 w - - 0 1";
        assert!(quiesce(fen) > evaluate(&parse(fen)));
    }

    #[test]
    fn quiescence_sees_checkmate() {
        let score = quiesce("R5k1/5ppp/8/8/8/8/8/K7 b - - 0 1");
        assert_eq!(mate_distance(score), Some(0));
    }

    #[test]
    fn no_horizon_effect() {
        // a one-ply search must not grab the protected pawn
        let result = search("4k3/8/2p5/3p4/8/8/8/3QK3 w - - 0 1", 1);
        assert_ne!(result.best_move.unwrap().to_string(), "d1d5");
        // the plain search used to end a line with a queen sacrifice on f2
        let result = search(Position::START_FEN, 4);
        assert!(result.score.abs() < 60, "{}", result.score);
    }
}
