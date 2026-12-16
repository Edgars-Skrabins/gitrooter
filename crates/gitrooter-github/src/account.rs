use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Account {
    pub id: u64,
    pub login: String,
    #[serde(rename = "name")]
    pub display_name: Option<String>,
    pub avatar_url: String,
}
