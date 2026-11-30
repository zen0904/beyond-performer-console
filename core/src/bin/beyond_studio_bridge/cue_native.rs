use serde::Serialize;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeCueImage {
    pub slot: u32,
    pub png_base64: String,
}
