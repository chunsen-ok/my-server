pub mod rules;
pub mod stats;

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordView {
    pub reps: u32,
    pub version: i64,
    pub updated_at: i64,
}
