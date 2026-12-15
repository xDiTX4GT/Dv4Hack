use axum::http::{HeaderMap, header::AUTHORIZATION};

use crate::{error::ApiError, util::text::token_from_authorization};

pub fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

pub fn authorization(headers: &HeaderMap) -> Option<String> {
    header_str(headers, AUTHORIZATION.as_str()).map(str::to_string)
}

pub fn require_authorization(headers: &HeaderMap) -> Result<String, ApiError> {
    authorization(headers)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::unauthorized("Unauthorized"))
}

pub fn token_from(authorization: &str) -> String {
    token_from_authorization(authorization)
}
