use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;

use super::{SearchLimits, SearchResult, Searcher, TranspositionTable};
use crate::nnue::Network;
use crate::position::{History, Position};

/// The search calls itself for every ply, so give it plenty of room.
pub(crate) const STACK_SIZE: usize = 16 * 1024 * 1024;

/// Everything the threads of one search have in common.
pub struct SharedSearch<'a> {
    pub table: &'a TranspositionTable,
    /// The positions of the game before the one to search.
    pub history: &'a History,
    /// `None` for the hand-written evaluation.
    pub network: Option<Arc<Network>>,
    /// Set from outside to end the search.
    pub stop: Arc<AtomicBool>,
}

impl SharedSearch<'_> {
    /// Searches with several threads at once, and calls `report` after every
    /// depth that the main one has finished.
    ///
    /// They all search the same position. What one of them finds out is in the
    /// table for the others, so together they get deeper. Only the main one
    /// looks at the limits and decides on the move.
    ///
    /// With more than one thread the result can differ from time to time.
    pub fn run(
        &self,
        threads: usize,
        position: &Position,
        limits: &SearchLimits,
        report: impl FnMut(&SearchResult),
    ) -> SearchResult {
        let helpers_stop = Arc::new(AtomicBool::new(false));
        let helper_nodes = Arc::new(AtomicU64::new(0));
        let searcher = |stop: &Arc<AtomicBool>| {
            Searcher::new(self.table, self.history.clone())
                .with_network(self.network.clone())
                .with_stop_flag(Arc::clone(stop))
        };
        thread::scope(|scope| {
            for number in 1..threads {
                let mut helper =
                    searcher(&helpers_stop).into_helper(number, Arc::clone(&helper_nodes));
                // If the system can't start another thread, the search goes on
                // with those it has.
                let _ =
                    thread::Builder::new()
                        .stack_size(STACK_SIZE)
                        .spawn_scoped(scope, move || {
                            helper.search(position, &SearchLimits::default());
                        });
            }
            let result = searcher(&self.stop)
                .with_helpers(Arc::clone(&helper_nodes))
                .search_and_report(position, limits, report);
            helpers_stop.store(true, Ordering::Relaxed);
            result
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::search::mate_distance;

    const KIWIPETE: &str = "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1";

    fn run(threads: usize, fen: &str, limits: &SearchLimits, stop: bool) -> SearchResult {
        let table = TranspositionTable::new(4);
        let shared = SharedSearch {
            table: &table,
            history: &History::new(),
            network: None,
            stop: Arc::new(AtomicBool::new(stop)),
        };
        shared.run(threads, &Position::from_fen(fen).unwrap(), limits, |_| {})
    }

    #[test]
    fn one_thread_searches_as_usual() {
        let table = TranspositionTable::new(4);
        let position = Position::from_fen(KIWIPETE).unwrap();
        let limits = SearchLimits::depth(5);
        let usual = Searcher::new(&table, History::new()).search(&position, &limits);
        let single = run(1, KIWIPETE, &limits, false);
        assert_eq!((single.score, single.nodes), (usual.score, usual.nodes));
        assert_eq!(single.pv, usual.pv);
    }

    #[test]
    fn several_threads_find_good_legal_moves() {
        for _ in 0..5 {
            let result = run(4, KIWIPETE, &SearchLimits::depth(6), false);
            assert_eq!(result.depth, 6);
            let mut position = Position::from_fen(KIWIPETE).unwrap();
            for &mv in &result.pv {
                assert!(position.legal_moves().contains(&mv), "{mv:?}");
                position = position.make_move(mv);
            }
            let mate = run(
                4,
                "kbK5/pp6/1P6/8/8/8/8/R7 w - - 0 1",
                &SearchLimits::depth(6),
                false,
            );
            assert_eq!(mate_distance(mate.score), Some(2));
            assert_eq!(mate.best_move.unwrap().to_string(), "a1a6");
        }
    }

    #[test]
    fn helpers_add_to_the_nodes_and_end_with_the_search() {
        let limits = SearchLimits {
            move_time: Some(Duration::from_millis(300)),
            ..SearchLimits::default()
        };
        // returning at all shows that the helpers have ended
        let result = run(4, KIWIPETE, &limits, false);
        assert!(result.time < Duration::from_secs(2), "{:?}", result.time);
        let alone = run(1, KIWIPETE, &limits, false);
        assert!(
            result.nodes > alone.nodes,
            "{} {}",
            result.nodes,
            alone.nodes
        );
    }

    #[test]
    fn there_is_a_move_even_if_stopped_at_once() {
        let result = run(4, KIWIPETE, &SearchLimits::default(), true);
        assert!(result.best_move.is_some());
    }
}
