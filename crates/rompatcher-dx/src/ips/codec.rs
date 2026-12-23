use super::{PatchError, Patch};

/// Decodes an IPS patch from raw bytes.
///
/// # Errors
///
/// Returns a [`PatchError`] if `raw` is not a valid IPS patch.
#[expect(clippy::todo, reason = "IPS stub pending implementation")]
pub fn decode(_raw: &[u8]) -> Result<Patch, PatchError> {
    todo!("implement IPS decode")
}

/// Encodes a well-formed IPS patch to bytes.
///
/// # Errors
///
/// Returns [`PatchError::CapacityExceeded`] if the encoded byte length exceeds platform capacity.
#[expect(clippy::todo, reason = "IPS stub pending implementation")]
pub fn encode(_patch: &Patch) -> Result<Vec<u8>, PatchError> {
    todo!("implement IPS encode")
}
