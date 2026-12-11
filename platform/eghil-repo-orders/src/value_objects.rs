//! Orders-owned value objects: immutable, validated, structurally equal.
//!
//! `Money` mirrors the representation of the foundation primitive
//! `eghil_foundation::MoneyCents` (`i64` minor units + `[u8; 3]` ISO-4217 code).
//! The foundation deliberately leaves multi-currency rules to domain packs
//! (`eghil-core/src/money.rs`: "multi-currency rules live in domain packs"), so
//! this pack adds the Orders rules — non-negative amounts, currency-consistent
//! arithmetic, quantity multiplication — without becoming a second global owner
//! of the money primitive. The store bridges `Money <-> MoneyCents` at the
//! persistence boundary; the pure domain stays anchored on `kernel` alone.

use kernel::domain::ValueObject;
use kernel::error::AppError;
use serde::{Deserialize, Serialize};

/// Parse an ISO-4217 code: exactly three uppercase ASCII letters.
fn parse_currency(currency: &str) -> Result<[u8; 3], AppError> {
    let bytes = currency.as_bytes();
    if bytes.len() != 3 || !bytes.iter().all(|b| b.is_ascii_uppercase()) {
        return Err(AppError::validation(format!(
            "invalid ISO-4217 currency {currency:?}: expected 3 uppercase letters"
        )));
    }
    Ok([bytes[0], bytes[1], bytes[2]])
}

/// An amount of money in integer minor units. Never floats. Non-negative in the
/// Orders context: a line price or an order total cannot be negative.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Money {
    amount: i64,
    currency: [u8; 3],
}

impl Money {
    pub fn new(amount: i64, currency: &str) -> Result<Self, AppError> {
        let currency = parse_currency(currency)?;
        if amount < 0 {
            return Err(AppError::validation(format!(
                "money amount must be non-negative, got {amount}"
            )));
        }
        Ok(Self { amount, currency })
    }

    pub fn zero(currency: &str) -> Result<Self, AppError> {
        Self::new(0, currency)
    }

    pub fn amount(&self) -> i64 {
        self.amount
    }

    pub fn currency(&self) -> [u8; 3] {
        self.currency
    }

    pub fn currency_str(&self) -> &str {
        // Guaranteed valid UTF-8 (uppercase ASCII) by `parse_currency`.
        std::str::from_utf8(&self.currency).unwrap_or("???")
    }

    fn same_currency(&self, other: &Money) -> Result<(), AppError> {
        if self.currency != other.currency {
            return Err(AppError::validation(format!(
                "currency mismatch: {} vs {}",
                self.currency_str(),
                other.currency_str()
            )));
        }
        Ok(())
    }

    /// Currency-consistent addition with an overflow guard.
    pub fn checked_add(&self, other: &Money) -> Result<Money, AppError> {
        self.same_currency(other)?;
        let amount = self
            .amount
            .checked_add(other.amount)
            .ok_or_else(|| AppError::validation("money addition overflowed i64 minor units"))?;
        Ok(Money {
            amount,
            currency: self.currency,
        })
    }

    /// Multiply by a positive quantity with an overflow guard.
    pub fn mul_quantity(&self, qty: Quantity) -> Result<Money, AppError> {
        let amount = self
            .amount
            .checked_mul(i64::from(qty.get()))
            .ok_or_else(|| {
                AppError::validation("money multiplication overflowed i64 minor units")
            })?;
        Ok(Money {
            amount,
            currency: self.currency,
        })
    }
}

impl ValueObject for Money {
    fn validate(&self) -> Result<(), AppError> {
        if self.amount < 0 {
            return Err(AppError::validation("money amount must be non-negative"));
        }
        Ok(())
    }
}

impl Serialize for Money {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct("Money", 2)?;
        state.serialize_field("amount", &self.amount)?;
        state.serialize_field("currency", self.currency_str())?;
        state.end()
    }
}

impl<'de> Deserialize<'de> for Money {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Repr {
            amount: i64,
            currency: String,
        }
        let Repr { amount, currency } = Repr::deserialize(deserializer)?;
        Money::new(amount, &currency).map_err(serde::de::Error::custom)
    }
}

/// A positive whole quantity of a line item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct Quantity {
    value: u32,
}

impl Quantity {
    pub fn new(value: u32) -> Result<Self, AppError> {
        if value == 0 {
            return Err(AppError::validation("quantity must be greater than zero"));
        }
        Ok(Self { value })
    }

    pub fn get(&self) -> u32 {
        self.value
    }
}

impl ValueObject for Quantity {
    fn validate(&self) -> Result<(), AppError> {
        if self.value == 0 {
            return Err(AppError::validation("quantity must be greater than zero"));
        }
        Ok(())
    }
}

impl TryFrom<u32> for Quantity {
    type Error = AppError;
    fn try_from(value: u32) -> Result<Self, AppError> {
        Quantity::new(value)
    }
}

impl From<Quantity> for u32 {
    fn from(q: Quantity) -> u32 {
        q.value
    }
}

/// A validated customer email address.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Email {
    value: String,
}

impl Email {
    pub fn new(value: impl Into<String>) -> Result<Self, AppError> {
        let value = value.into();
        validate_email(&value)?;
        Ok(Self { value })
    }

    pub fn as_str(&self) -> &str {
        &self.value
    }
}

/// Conservative structural validation, fail-closed on malformed input. This is
/// not a full RFC 5322 parser; it rejects the inputs that matter at the edge
/// (missing/duplicate `@`, empty parts, whitespace, undotted domain, overlong).
fn validate_email(value: &str) -> Result<(), AppError> {
    if value.len() > 254 {
        return Err(AppError::validation("email exceeds 254 characters"));
    }
    if value.chars().any(|c| c.is_whitespace()) {
        return Err(AppError::validation("email must not contain whitespace"));
    }
    let mut parts = value.split('@');
    let local = parts.next().unwrap_or("");
    let domain = parts.next().unwrap_or("");
    if parts.next().is_some() {
        return Err(AppError::validation("email must contain exactly one '@'"));
    }
    if local.is_empty() || local.len() > 64 {
        return Err(AppError::validation(
            "email local part must be 1..=64 characters",
        ));
    }
    if domain.is_empty()
        || !domain.contains('.')
        || domain.starts_with('.')
        || domain.ends_with('.')
        || domain.contains("..")
    {
        return Err(AppError::validation(
            "email domain must be a dotted host name",
        ));
    }
    Ok(())
}

impl ValueObject for Email {
    fn validate(&self) -> Result<(), AppError> {
        validate_email(&self.value)
    }
}

impl TryFrom<String> for Email {
    type Error = AppError;
    fn try_from(value: String) -> Result<Self, AppError> {
        Email::new(value)
    }
}

impl From<Email> for String {
    fn from(e: Email) -> String {
        e.value
    }
}
