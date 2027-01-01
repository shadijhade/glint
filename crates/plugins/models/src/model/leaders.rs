//! Joins things to groups. Each group has a leader, which is the lowest number in it.

use super::small;
use crate::memory::too_large;
use glint_plugin::fault::Done;

/// For each of `count` things the leader that is asked next. At first each leads itself.
pub fn leaders_of(count: usize) -> Done<Vec<u32>> {
    let mut leaders = Vec::new();
    leaders.try_reserve_exact(count).map_err(|_| too_large())?;
    leaders.extend(0..small(count));
    Ok(leaders)
}

/// The leader of the group that a thing is in.
pub fn leader_of(leaders: &mut [u32], number: u32) -> u32 {
    let mut leader = number;
    // Each that is asked on the way skips one from now on, so that no way stays long.
    loop {
        let next = leaders[leader as usize];
        if next == leader {
            return leader;
        }
        let over = leaders[next as usize];
        leaders[leader as usize] = over;
        leader = over;
    }
}

/// Makes one group of the two that these things are in.
pub fn join(leaders: &mut [u32], one: u32, other: u32) {
    let (first, second) = (leader_of(leaders, one), leader_of(leaders, other));
    leaders[first.max(second) as usize] = first.min(second);
}
