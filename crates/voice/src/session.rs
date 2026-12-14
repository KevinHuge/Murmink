//! The commit permit is consumed before any OS side effect. Stale callbacks can
//! neither write nor release a newer session's permit.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Idle,
    Recording,
    Recognizing,
    Rewriting,
    Delivering,
}
#[derive(Default)]
pub struct Session {
    id: u64,
    phase: Stage,
}
impl Session {
    pub fn stage(&self) -> Stage {
        self.phase
    }
    pub fn id(&self) -> u64 {
        self.id
    }
    pub fn start(&mut self) -> Option<u64> {
        if self.phase != Stage::Idle {
            return None;
        }
        self.id += 1;
        self.phase = Stage::Recording;
        Some(self.id)
    }
    pub fn advance(&mut self, id: u64, to: Stage) -> bool {
        use Stage::*;
        if self.id != id
            || !matches!(
                (self.phase, to),
                (Recording, Recognizing)
                    | (Recognizing, Rewriting)
                    | (Rewriting, Delivering)
                    | (Delivering, Idle)
            )
        {
            return false;
        }
        self.phase = to;
        true
    }
    pub fn cancel(&mut self, id: u64) -> bool {
        if self.id != id || matches!(self.phase, Stage::Idle | Stage::Delivering) {
            return false;
        }
        self.phase = Stage::Idle;
        true
    }
}
#[cfg(test)]
mod tests {
    use super::{Session, Stage::*};
    #[test]
    fn stale_result_cannot_commit() {
        let mut s = Session::default();
        let a = s.start().unwrap();
        assert!(s.advance(a, Recognizing));
        assert!(s.advance(a, Rewriting));
        assert!(s.cancel(a));
        let b = s.start().unwrap();
        assert!(!s.advance(a, Delivering));
        assert!(!s.cancel(a));
        assert!(s.advance(b, Recognizing));
        assert!(s.advance(b, Rewriting));
        assert!(s.advance(b, Delivering));
        assert!(!s.advance(b, Delivering));
        assert!(!s.cancel(b));
        assert!(s.advance(b, Idle));
    }
}
