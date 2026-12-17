//! The cost of the internet connection, from the Windows Runtime class `NetworkInformation`.

use windows::Networking::Connectivity::{NetworkCostType, NetworkInformation};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};

/// What the internet connection costs. A part that Windows can't read is unknown or false.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConnectionCost {
    /// How the connection is charged.
    pub plan: CostPlan,
    /// Whether the connection is roaming outside its provider's network.
    pub roaming: bool,
    /// Whether the connection is over the data limit of its plan.
    pub over_limit: bool,
    /// Whether the connection is near the data limit of its plan.
    pub near_limit: bool,
}

impl ConnectionCost {
    /// Whether the connection is metered, meaning a fixed or variable plan, roaming, or a data limit reached or near.
    #[must_use]
    pub fn is_metered(self) -> bool {
        matches!(self.plan, CostPlan::Fixed | CostPlan::Variable) || self.roaming || self.over_limit || self.near_limit
    }
}

/// How a connection is charged, from `NetworkCostType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CostPlan {
    /// Not known.
    Unknown,
    /// Without a data limit.
    Unrestricted,
    /// Unrestricted up to a data limit.
    Fixed,
    /// Charged by the byte.
    Variable,
}

impl CostPlan {
    /// The plan for `plan`, with any value that later Windows versions add read as unknown.
    fn from_winrt(plan: NetworkCostType) -> Self {
        match plan {
            NetworkCostType::Unrestricted => Self::Unrestricted,
            NetworkCostType::Fixed => Self::Fixed,
            NetworkCostType::Variable => Self::Variable,
            _ => Self::Unknown,
        }
    }
}

/// What the internet connection costs, asked on a thread of its own in the Windows Runtime's multithreaded apartment,
/// so that the calling thread's apartment doesn't matter. `None` when there is no internet connection, or its cost
/// can't be read.
#[must_use]
pub fn connection_cost() -> Option<ConnectionCost> {
    std::thread::Builder::new()
        .name("connection-cost".into())
        .spawn(read_cost)
        .ok()?
        .join()
        .ok()
        .flatten()
}

/// [`connection_cost`] on the calling thread, which stays in the Windows Runtime's multithreaded apartment until it
/// ends.
fn read_cost() -> Option<ConnectionCost> {
    // On failure, windows-rs runs the calls below in the process's implicit multithreaded apartment.
    // SAFETY: no pointers.
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let cost = NetworkInformation::GetInternetConnectionProfile()
        .ok()?
        .GetConnectionCost()
        .ok()?;
    Some(ConnectionCost {
        plan: cost.NetworkCostType().map_or(CostPlan::Unknown, CostPlan::from_winrt),
        roaming: cost.Roaming().unwrap_or(false),
        over_limit: cost.OverDataLimit().unwrap_or(false),
        near_limit: cost.ApproachingDataLimit().unwrap_or(false),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::Sta;

    fn cost(plan: CostPlan) -> ConnectionCost {
        ConnectionCost {
            plan,
            roaming: false,
            over_limit: false,
            near_limit: false,
        }
    }

    #[test]
    fn a_plan_with_a_limit_or_by_the_byte_is_metered_and_so_is_roaming_or_a_limit_reached() {
        assert!(!cost(CostPlan::Unknown).is_metered());
        assert!(!cost(CostPlan::Unrestricted).is_metered());
        assert!(cost(CostPlan::Fixed).is_metered());
        assert!(cost(CostPlan::Variable).is_metered());
        let unrestricted = cost(CostPlan::Unrestricted);
        assert!(
            ConnectionCost {
                roaming: true,
                ..unrestricted
            }
            .is_metered()
        );
        assert!(
            ConnectionCost {
                over_limit: true,
                ..unrestricted
            }
            .is_metered()
        );
        assert!(
            ConnectionCost {
                near_limit: true,
                ..unrestricted
            }
            .is_metered()
        );
    }

    #[test]
    fn plans_are_read_from_windows_values() {
        assert_eq!(
            [
                NetworkCostType::Unknown,
                NetworkCostType::Unrestricted,
                NetworkCostType::Fixed,
                NetworkCostType::Variable,
                NetworkCostType(7),
            ]
            .map(CostPlan::from_winrt),
            [
                CostPlan::Unknown,
                CostPlan::Unrestricted,
                CostPlan::Fixed,
                CostPlan::Variable,
                CostPlan::Unknown,
            ]
        );
    }

    #[test]
    fn the_cost_is_asked_on_a_thread_of_its_own() {
        std::thread::Builder::new()
            .name("connection-cost-test".into())
            .spawn(|| {
                // Either answer is right on some PC.
                let _ = connection_cost();
                // Had this thread joined the multithreaded apartment, it couldn't enter a single-threaded one.
                let entered = Sta::enter().map(drop);
                assert!(entered.is_ok(), "{entered:?}");
            })
            .expect("the thread starts")
            .join()
            .expect("the thread finishes");
    }
}
