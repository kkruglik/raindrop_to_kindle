use serde::Deserialize;

use crate::{domain::UserId, errors::RaindropError};

#[derive(Debug, Clone)]
pub(crate) struct RaindropToken(pub(crate) String);

#[derive(Debug, Deserialize)]
pub(crate) struct RaindropItemId(pub(crate) i64);

#[derive(Debug, Copy, Clone, Deserialize)]
pub(crate) struct RaindropCollectionId(pub(crate) i64);

#[derive(Debug, Deserialize)]
pub(crate) struct RaindropItem {
    #[serde(rename = "_id")]
    pub(crate) id: RaindropItemId,

    pub(crate) title: String,

    #[serde(rename = "link")]
    pub(crate) url: String,

    #[serde(rename = "created")]
    pub(crate) created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Deserialize)]
struct RaindropItems {
    items: Vec<RaindropItem>,
}

#[derive(Debug, Deserialize)]
struct RaindropCollectionResponse {
    item: RaindropApiCollection,
}

#[derive(Debug, Deserialize)]
pub(crate) struct RaindropApiCollection {
    #[serde(rename = "_id")]
    pub(crate) id: RaindropCollectionId,
    pub(crate) title: String,
}

#[derive(Debug)]
pub(crate) struct RaindropCollection {
    pub(crate) id: RaindropCollectionId,
    user_id: UserId,
    title: String,
    last_synced_at: chrono::NaiveDateTime,
}

impl RaindropCollection {
    pub(crate) fn new(
        id: RaindropCollectionId,
        user_id: UserId,
        title: &str,
        last_synced_at: chrono::NaiveDateTime,
    ) -> Self {
        RaindropCollection {
            id,
            user_id,
            last_synced_at,
            title: title.to_string(),
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct RaindropApiClient {
    client: reqwest::Client,
    raindrops_endpoint: String,
    collections_endpoint: String,
}

impl RaindropApiClient {
    pub(crate) fn new(client: reqwest::Client) -> Self {
        RaindropApiClient {
            client,
            raindrops_endpoint: "https://api.raindrop.io/rest/v1/raindrops".to_string(),
            collections_endpoint: "https://api.raindrop.io/rest/v1/collection".to_string(),
        }
    }

    pub(crate) fn validate_user_token(token: &RaindropToken) {
        todo!()
    }

    pub(crate) async fn fetch_collection_metadata(
        &self,
        collection_id: RaindropCollectionId,
        token: &RaindropToken,
    ) -> Result<RaindropApiCollection, RaindropError> {
        let url = format!("{}/{}", self.collections_endpoint, collection_id.0);
        let response = self
            .client
            .get(url)
            .bearer_auth(&token.0)
            .send()
            .await
            .map_err(RaindropError::Request)?;

        match response.status() {
            reqwest::StatusCode::OK => response
                .json::<RaindropCollectionResponse>()
                .await
                .map(|body| body.item)
                .map_err(RaindropError::Decode),
            reqwest::StatusCode::UNAUTHORIZED => Err(RaindropError::Unauthorized),
            reqwest::StatusCode::NOT_FOUND => Err(RaindropError::CollectionNotFound(collection_id)),
            other => Err(RaindropError::UnexpectedStatus(other)),
        }
    }

    pub(crate) async fn fetch_collection_items(
        &self,
        collection_id: RaindropCollectionId,
        token: &RaindropToken,
    ) -> Result<Vec<RaindropItem>, RaindropError> {
        let url = format!("{}/{}", self.raindrops_endpoint, collection_id.0);
        let response = self
            .client
            .get(url)
            .bearer_auth(&token.0)
            .query(&[("perpage", "50"), ("page", "0")])
            .send()
            .await
            .map_err(RaindropError::Request)?;

        match response.status() {
            reqwest::StatusCode::OK => response
                .json::<RaindropItems>()
                .await
                .map(|body| body.items)
                .map_err(RaindropError::Decode),
            reqwest::StatusCode::UNAUTHORIZED => Err(RaindropError::Unauthorized),
            reqwest::StatusCode::NOT_FOUND => Err(RaindropError::CollectionNotFound(collection_id)),
            other => Err(RaindropError::UnexpectedStatus(other)),
        }
    }
}
