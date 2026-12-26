//! Throwaway bounded counter for Phase 0. Phase 1 deletes it.
use vstd::prelude::*;

verus! {

/// Returns the next count, never above `limit`.
/// There is no precondition: the caller is not verified, so none could be relied on.
pub fn next_count(count: u32, limit: u32) -> (next: u32)
    ensures
        next <= limit,
        count < limit ==> next == count + 1,
        count >= limit ==> next == limit,
{
    if count <= limit { count + 1 } else { limit }
}

} // verus!

#[cfg(test)]
mod tests {
    use super::next_count;

    #[test]
    fn counts_up_and_stops_at_the_limit() {
        assert_eq!(next_count(0, 3), 1);
        assert_eq!(next_count(2, 3), 3);
        assert_eq!(next_count(3, 3), 3);
        assert_eq!(next_count(9, 3), 3);
        assert_eq!(next_count(0, 0), 0);
        assert_eq!(next_count(u32::MAX, u32::MAX), u32::MAX);
    }
}
