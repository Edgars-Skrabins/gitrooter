use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use gix::ObjectId;

use crate::Result;

const REMEMBERED_PAIRS: usize = 10_000;
const OBJECT_CACHE_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct AheadBehind {
    pub(crate) ahead: usize,
    pub(crate) behind: usize,
}

#[derive(Clone, Default)]
pub(crate) struct AheadBehindCounts {
    known: Arc<Mutex<HashMap<(ObjectId, ObjectId), AheadBehind>>>,
}

impl AheadBehindCounts {
    pub(crate) fn count(
        &self,
        repo: &mut gix::Repository,
        local: ObjectId,
        other: ObjectId,
    ) -> Result<AheadBehind> {
        if local == other {
            return Ok(AheadBehind::default());
        }
        let pair = (local, other);
        let remembers = !repo.is_shallow()?;
        if remembers && let Some(known) = self.lock().get(&pair) {
            return Ok(*known);
        }
        repo.object_cache_size_if_unset(OBJECT_CACHE_BYTES);
        let counts = repo.ahead_behind_counts(local, other)?;
        let counts = AheadBehind {
            ahead: counts.ahead,
            behind: counts.behind,
        };
        if remembers {
            let mut known = self.lock();
            if known.len() >= REMEMBERED_PAIRS {
                known.clear();
            }
            known.insert(pair, counts);
        }
        Ok(counts)
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<(ObjectId, ObjectId), AheadBehind>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
