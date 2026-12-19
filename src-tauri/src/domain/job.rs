use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Draft,
    Separating,
    Transcribing,
    Reviewing,
    Packaged,
}

impl Stage {
    /// 返回流水线中的下一个阶段；`Packaged` 为终态。
    pub fn next(self) -> Option<Stage> {
        match self {
            Stage::Draft => Some(Stage::Separating),
            Stage::Separating => Some(Stage::Transcribing),
            Stage::Transcribing => Some(Stage::Reviewing),
            Stage::Reviewing => Some(Stage::Packaged),
            Stage::Packaged => None,
        }
    }

    /// 只允许相邻向前推进；跳级与回退一律拒绝。
    pub fn can_advance_to(self, target: Stage) -> bool {
        self.next() == Some(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_skipping_stages() {
        assert!(!Stage::Draft.can_advance_to(Stage::Reviewing));
        assert!(!Stage::Draft.can_advance_to(Stage::Packaged));
        assert!(!Stage::Reviewing.can_advance_to(Stage::Draft));
    }

    #[test]
    fn accepts_adjacent() {
        assert!(Stage::Draft.can_advance_to(Stage::Separating));
        assert!(Stage::Reviewing.can_advance_to(Stage::Packaged));
    }

    #[test]
    fn stage_next_walks_all_states() {
        assert_eq!(Stage::Draft.next(), Some(Stage::Separating));
        assert_eq!(Stage::Separating.next(), Some(Stage::Transcribing));
        assert_eq!(Stage::Transcribing.next(), Some(Stage::Reviewing));
        assert_eq!(Stage::Reviewing.next(), Some(Stage::Packaged));
        assert_eq!(Stage::Packaged.next(), None);
    }
}
