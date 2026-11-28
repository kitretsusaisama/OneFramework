//! Composable business rules over the Order aggregate, implementing the kernel
//! `Specification` contract. These give the specification port a production
//! consumer; the guest's list/query path and the invariant suite compose them
//! with `AndSpecification` / `OrSpecification` / `NotSpecification`.

use kernel::domain::Specification;

use crate::order::{Order, OrderStatus};
use crate::value_objects::Money;

/// Order total meets or exceeds a threshold in the same currency. A total that
/// cannot be computed (currency/overflow error) never satisfies the rule.
pub struct HighValueOrder {
    pub threshold: Money,
}

impl Specification<Order> for HighValueOrder {
    fn is_satisfied_by(&self, candidate: &Order) -> bool {
        match candidate.total() {
            Ok(total) => {
                total.currency() == self.threshold.currency()
                    && total.amount() >= self.threshold.amount()
            }
            Err(_) => false,
        }
    }
}

/// Order has been paid.
pub struct IsPaid;

impl Specification<Order> for IsPaid {
    fn is_satisfied_by(&self, candidate: &Order) -> bool {
        candidate.status() == OrderStatus::Paid
    }
}

/// Order has been invoiced.
pub struct IsInvoiced;

impl Specification<Order> for IsInvoiced {
    fn is_satisfied_by(&self, candidate: &Order) -> bool {
        candidate.status() == OrderStatus::Invoiced
    }
}

/// Order has at least one line item.
pub struct HasLines;

impl Specification<Order> for HasLines {
    fn is_satisfied_by(&self, candidate: &Order) -> bool {
        !candidate.lines().is_empty()
    }
}
