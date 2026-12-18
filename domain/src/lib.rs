//! Pure grocery-list domain types.
//!
//! This crate owns the vocabulary shared by every shell. It performs no I/O
//! and has no CRDT, transport, FFI, or UI dependencies.

use std::fmt;

/// A single grocery item as displayed by every shell.
///
/// `order` is the zero-based position of the item in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroceryItem {
    pub id: String,
    pub name: String,
    pub checked: bool,
    pub order: u32,
}

impl GroceryItem {
    /// Validates the id and name and returns a new unchecked item.
    ///
    /// Adapters set `order` when they append the item to the list.
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        order: u32,
    ) -> Result<Self, DomainError> {
        let id = id.into();
        if id.trim().is_empty() {
            return Err(DomainError::EmptyId);
        }
        let name = normalize_name(&name.into())?;
        Ok(Self {
            id,
            name,
            checked: false,
            order,
        })
    }
}

/// Trims a grocery item name and rejects it when nothing remains.
pub fn normalize_name(name: &str) -> Result<String, DomainError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(DomainError::EmptyName);
    }
    Ok(trimmed.to_owned())
}

/// A mutation a grocery store can apply.
///
/// `Add` carries the caller-generated id so the domain stays deterministic;
/// id generation belongs at the application/FFI edge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GroceryCommand {
    Add { id: String, name: String },
    ToggleChecked { id: String },
    Move { id: String, to_index: u32 },
    Remove { id: String },
}

/// Reasons a grocery command or item can be rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DomainError {
    EmptyName,
    EmptyId,
    DuplicateItem(String),
    ItemNotFound(String),
    MoveOutOfBounds { index: u32, len: u32 },
}

impl fmt::Display for DomainError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyName => formatter.write_str("item name must not be empty"),
            Self::EmptyId => formatter.write_str("item id must not be empty"),
            Self::DuplicateItem(id) => write!(formatter, "item already exists: {id}"),
            Self::ItemNotFound(id) => write!(formatter, "item not found: {id}"),
            Self::MoveOutOfBounds { index, len } => {
                write!(
                    formatter,
                    "cannot move item to index {index} in a list of {len} items"
                )
            }
        }
    }
}

impl std::error::Error for DomainError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_item_trims_and_starts_unchecked() {
        assert_eq!(
            GroceryItem::new("milk", "  Oat milk  ", 3),
            Ok(GroceryItem {
                id: "milk".to_owned(),
                name: "Oat milk".to_owned(),
                checked: false,
                order: 3,
            })
        );
    }

    #[test]
    fn new_item_rejects_blank_fields() {
        assert_eq!(
            GroceryItem::new("milk", " \t ", 0),
            Err(DomainError::EmptyName)
        );
        assert_eq!(
            GroceryItem::new("  ", "Oat milk", 0),
            Err(DomainError::EmptyId)
        );
    }

    #[test]
    fn errors_render_for_the_user() {
        assert_eq!(
            DomainError::MoveOutOfBounds { index: 4, len: 2 }.to_string(),
            "cannot move item to index 4 in a list of 2 items"
        );
    }
}
