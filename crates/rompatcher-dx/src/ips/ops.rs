use super::{Patch, PatchError};

/// Applies a well-formed IPS patch to `source`.
///
/// # Errors
///
/// Returns [`PatchError::CapacityExceeded`] if the target ROM length exceeds platform capacity.
#[expect(clippy::todo, reason = "IPS stub pending implementation")]
pub fn apply(_source: &[u8], _patch: &Patch) -> Result<Vec<u8>, PatchError> {
    todo!("implement IPS apply")
}

/// Creates an IPS patch transforming `source` into `target`.
///
/// # Errors
///
/// Returns [`PatchError::TargetTooLargeToShrink`] or [`PatchError::HighOffsetMismatch`]
/// if `(source, target)` cannot be represented as an IPS patch, or
/// [`PatchError::CapacityExceeded`] if the created patch exceeds platform capacity.
#[expect(clippy::todo, reason = "IPS stub pending implementation")]
pub fn create(_source: &[u8], _target: &[u8]) -> Result<Vec<u8>, PatchError> {
    todo!("implement IPS create")
}
