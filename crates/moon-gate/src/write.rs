//! The answer to a yes for a change. The gate judges a change but does not
//! allow one yet: nothing here can write a file.

use super::Refusal;

/// The answer to a yes for a change Rook can't make.
pub(super) fn no_change() -> Refusal {
	Refusal::new("Rook can't make a change yet, so nothing was changed".into())
}
