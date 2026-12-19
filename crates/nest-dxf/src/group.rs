//! Stage 13 (PLAN §7.3): identical parts → one part with a quantity; mirror images linked.

use crate::import::{ImportedPart, Question};
use crate::options::ImportOptions;

/// Groups identical parts (filled in by T1.8; for now every part stays on its own).
pub fn group_parts(
    parts: Vec<ImportedPart>,
    _opts: &ImportOptions,
    _questions: &mut Vec<Question>,
) -> Vec<ImportedPart> {
    parts
}
