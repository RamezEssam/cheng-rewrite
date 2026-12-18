use std::sync::Arc;

use crate::eval;
use crate::nnue::{Network, NnueEvaluator};
use crate::position::Position;

/// The evaluation a search uses.
pub(super) enum Evaluator {
    /// The hand-written one.
    Classical,
    Nnue(NnueEvaluator),
}

impl Evaluator {
    /// Uses `network`, or the hand-written evaluation without one.
    pub(super) fn new(network: Option<Arc<Network>>) -> Self {
        network.map_or(Self::Classical, |network| {
            Self::Nnue(NnueEvaluator::new(network))
        })
    }

    /// The score in centipawns for the side to move.
    pub(super) fn evaluate(&mut self, position: &Position) -> i32 {
        match self {
            Self::Classical => eval::evaluate(position),
            Self::Nnue(evaluator) => evaluator.evaluate(position),
        }
    }
}
