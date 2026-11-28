//! Entity trait and Identifiable contracts.

use std::hash::Hash;

/// An Entity is an object defined by its identity rather than its attributes.
pub trait Entity: Send + Sync {
    type Id: Clone + Eq + Hash + Send + Sync + 'static;

    /// Return a reference to the entity's unique identity.
    fn id(&self) -> &Self::Id;
}

/// Generic identifiable trait for types with an extractable key.
pub trait Identifiable<Id> {
    fn id(&self) -> &Id;
}

impl<T: Entity> Identifiable<T::Id> for T {
    fn id(&self) -> &T::Id {
        Entity::id(self)
    }
}
