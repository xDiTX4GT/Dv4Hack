use sqlx::FromRow;

#[derive(Debug, Clone, FromRow)]
pub struct CheatNetworkAccountRow {
    pub id: i64,
    pub name: String,
    pub cookie_token: String,
    pub user_id: Option<String>,
    pub active: bool,
}
