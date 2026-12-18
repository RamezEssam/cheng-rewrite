//! How long a search may take.

use std::time::{Duration, Instant};

use crate::chess_move::Move;

/// When a search has to end. Whatever is reached first counts, and without any
/// limit it only ends when told to.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchLimits {
    pub depth: Option<u16>,
    pub nodes: Option<u64>,
    /// Use this much time for the move.
    pub move_time: Option<Duration>,
    /// Spread the time on this clock over the rest of the game.
    pub clock: Option<Clock>,
}

impl SearchLimits {
    /// Only a depth limit.
    #[must_use]
    pub fn depth(depth: u16) -> Self {
        Self {
            depth: Some(depth),
            ..Self::default()
        }
    }
}

/// The clock of the side to move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clock {
    pub remaining: Duration,
    /// Added after every move.
    pub increment: Duration,
    /// Moves until more time is added, or `None` if this is all there is.
    pub moves_to_go: Option<u32>,
}

/// Kept in reserve for sending the move and other delays.
const OVERHEAD: Duration = Duration::from_millis(30);

/// How many more moves to expect when the clock doesn't say.
const EXPECTED_MOVES: u32 = 30;

/// The two times that end a search.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Budget {
    /// Don't start another depth after this.
    soft: Duration,
    /// Whether the soft limit may be moved, depending on how the search goes.
    is_flexible: bool,
    /// Stop at once after this.
    hard: Duration,
}

impl Budget {
    fn for_move_time(time: Duration) -> Self {
        let usable = usable(time);
        Self {
            soft: usable,
            hard: usable,
            is_flexible: false,
        }
    }

    fn for_clock(clock: Clock) -> Self {
        let usable = usable(clock.remaining);
        let moves = clock.moves_to_go.unwrap_or(EXPECTED_MOVES).max(1);
        let target = usable / moves + clock.increment * 3 / 4;
        // Never plan with more than is on the clock: the increment only comes
        // after the move. And unless new time follows, keep half for later.
        let most = if moves == 1 { usable } else { usable / 2 };
        Self {
            // another depth usually takes longer than all the ones before it
            soft: (target * 3 / 5).min(most),
            hard: (target * 3).min(most),
            is_flexible: true,
        }
    }
}

/// `time` without the reserve, or half of it if there is hardly any left.
fn usable(time: Duration) -> Duration {
    time.saturating_sub(OVERHEAD).max(time / 2)
}

/// From this many depths with the same best move on, the choice counts as clear.
const CLEAR_CHOICE: u32 = 6;

/// A score that falls by this much from one depth to the next is trouble.
const TROUBLE: i32 = 30;

/// The running clock of one search.
pub(super) struct Timer {
    start: Instant,
    budget: Option<Budget>,
    best_move: Option<Move>,
    /// How many depths in a row have had the same best move.
    stability: u32,
    score: i32,
    is_in_trouble: bool,
}

impl Timer {
    pub(super) fn start(limits: &SearchLimits) -> Self {
        let by_move = limits.move_time.map(Budget::for_move_time);
        let by_clock = limits.clock.map(Budget::for_clock);
        Self {
            start: Instant::now(),
            budget: by_move.or(by_clock),
            best_move: None,
            stability: 0,
            score: 0,
            is_in_trouble: false,
        }
    }

    /// Takes note of the result of a finished depth.
    pub(super) fn update(&mut self, best_move: Option<Move>, score: i32) {
        self.is_in_trouble = self.best_move.is_some() && score <= self.score - TROUBLE;
        self.stability = if self.best_move == best_move {
            self.stability + 1
        } else {
            0
        };
        self.best_move = best_move;
        self.score = score;
    }

    /// The soft limit, adapted to the position: less time if the same move keeps
    /// coming out best, more if it has just changed or the score is falling.
    fn soft_limit(&self, budget: Budget) -> Duration {
        if !budget.is_flexible {
            return budget.soft;
        }
        // from 140% right after a change down to 80%
        let mut percent = 140 - 10 * self.stability.min(CLEAR_CHOICE);
        if self.is_in_trouble {
            percent += 40;
        }
        (budget.soft * percent / 100).min(budget.hard)
    }

    pub(super) fn elapsed(&self) -> Duration {
        self.start.elapsed()
    }

    /// Whether there's no point in starting another depth.
    pub(super) fn is_soft_limit_reached(&self) -> bool {
        self.budget
            .is_some_and(|budget| self.elapsed() >= self.soft_limit(budget))
    }

    /// Whether the search has to stop right now.
    pub(super) fn is_hard_limit_reached(&self) -> bool {
        self.budget.is_some_and(|b| self.elapsed() >= b.hard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chess_move::MoveFlag;
    use crate::types::Square;

    fn ms(milliseconds: u64) -> Duration {
        Duration::from_millis(milliseconds)
    }

    fn budget(remaining: u64, increment: u64, moves_to_go: Option<u32>) -> Budget {
        Budget::for_clock(Clock {
            remaining: ms(remaining),
            increment: ms(increment),
            moves_to_go,
        })
    }

    #[test]
    fn never_plans_more_than_the_clock_has() {
        for remaining in [0, 1, 10, 30, 31, 50, 100, 1_000, 60_000, 5_400_000] {
            for increment in [0, 100, 2_000, 30_000] {
                for moves in [None, Some(0), Some(1), Some(2), Some(40)] {
                    let budget = budget(remaining, increment, moves);
                    let case = format!("{remaining}+{increment} {moves:?}: {budget:?}");
                    assert!(budget.soft <= budget.hard, "{case}");
                    assert!(budget.hard <= ms(remaining), "{case}");
                    if remaining > 60 {
                        assert!(budget.hard + OVERHEAD <= ms(remaining), "{case}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_big_increment_does_not_lose_on_time() {
        // the old engine planned to think for 1.95 seconds here
        assert!(budget(30, 2_000, None).hard < ms(30));
    }

    #[test]
    fn normal_games_get_sensible_times() {
        // 5 minutes: some seconds for a move, with room for a hard one
        let blitz = budget(300_000, 0, None);
        assert!((ms(4_000)..ms(10_000)).contains(&blitz.soft), "{blitz:?}");
        assert!((ms(20_000)..ms(40_000)).contains(&blitz.hard), "{blitz:?}");
        // an increment is worth using
        assert!(budget(300_000, 3_000, None).soft > blitz.soft);
        // the last move before new time may use everything
        assert_eq!(budget(10_000, 0, Some(1)).hard, ms(9_970));
        // the fewer moves are left, the more time for each
        assert!(budget(60_000, 0, Some(5)).soft > budget(60_000, 0, Some(40)).soft);
    }

    #[test]
    fn a_whole_game_never_runs_out() {
        for increment in [0, 50, 1_000] {
            let mut remaining = ms(60_000);
            for _ in 0..300 {
                // the worst case: every move takes the hard limit and a delay
                let clock = Clock {
                    remaining,
                    increment: ms(increment),
                    moves_to_go: None,
                };
                let used = Budget::for_clock(clock).hard;
                let left = remaining.checked_sub(used).expect("lost on time");
                assert!(!left.is_zero());
                remaining = left + ms(increment);
            }
        }
    }

    #[test]
    fn move_time_is_used_almost_fully() {
        let budget = Budget::for_move_time(ms(1_000));
        assert_eq!((budget.soft, budget.hard), (ms(970), ms(970)));
        assert_eq!(Budget::for_move_time(ms(10)).hard, ms(5));
    }

    #[test]
    fn no_time_limit_means_no_budget() {
        let timer = Timer::start(&SearchLimits::depth(5));
        assert!(!timer.is_soft_limit_reached() && !timer.is_hard_limit_reached());
    }

    #[test]
    fn soft_limit_follows_the_search() {
        let limits = SearchLimits {
            clock: Some(Clock {
                remaining: ms(300_000),
                increment: Duration::ZERO,
                moves_to_go: None,
            }),
            ..SearchLimits::default()
        };
        let mut timer = Timer::start(&limits);
        let budget = timer.budget.unwrap();
        let is_percent =
            |timer: &Timer, percent: u32| timer.soft_limit(budget) == budget.soft * percent / 100;
        let first = Some(Move::new(Square::E2, Square::E4, MoveFlag::DoublePush));
        let second = Some(Move::new(Square::D2, Square::D4, MoveFlag::DoublePush));

        timer.update(first, 20);
        assert!(is_percent(&timer, 140));
        // the longer it stays the same, the less time
        for _ in 0..10 {
            timer.update(first, 20);
        }
        assert!(is_percent(&timer, 80));
        // a falling score asks for more, a rising one doesn't
        timer.update(first, -20);
        assert!(is_percent(&timer, 120));
        timer.update(first, 200);
        assert!(is_percent(&timer, 80));
        // and so does a change of mind
        timer.update(second, 190);
        assert!(is_percent(&timer, 140));
        timer.update(first, 100);
        assert!(is_percent(&timer, 180));
        // but never more than the hard limit
        assert!(timer.soft_limit(budget) <= budget.hard);
    }

    #[test]
    fn fixed_move_time_is_not_changed() {
        let limits = SearchLimits {
            move_time: Some(ms(1_000)),
            ..SearchLimits::default()
        };
        let mut timer = Timer::start(&limits);
        let budget = timer.budget.unwrap();
        for _ in 0..10 {
            timer.update(None, 0);
        }
        assert_eq!(timer.soft_limit(budget), ms(970));
    }
}
