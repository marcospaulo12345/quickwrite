//! Deterministic text masking & validation contract (implemented in Phase 3, D-013).

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaskedPayload {
    pub masked_text: String,
    pub code_blocks: Vec<String>,
    pub urls: Vec<String>,
}
