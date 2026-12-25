use crate::protocol::{Reply, Request};

/// Something an inspector asks, on its way to the thread that can answer.
pub struct Job {
    pub request: Request,
    /// Dropped without a call if there is no answer.
    pub answer: Box<dyn FnOnce(Reply) + Send>,
}
