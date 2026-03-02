use anyhow::Context;
use qdrant_client::qdrant::{
    value::Kind, CreateCollectionBuilder, Distance, PointStruct, QueryPointsBuilder,
    UpsertPointsBuilder, VectorParamsBuilder,
};
use qdrant_client::Qdrant;
use serde::{Deserialize, Serialize};

pub const DEFAULT_COLLECTION: &str = "documents";

// ── Qdrant gRPC client ───────────────────────────────────────────

#[derive(Clone)]
pub struct QdrantVectorClient {
    client: Qdrant,
    dimension: u64,
}

/// A single document chunk ready to be inserted into Qdrant.
#[derive(Debug, Clone, Serialize)]
pub struct DocumentChunk {
    pub text: String,
    pub source_file: String,
    pub chunk_index: i64,
    pub embedding: Vec<f32>,
}

/// A single search hit returned by Qdrant.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    pub text: String,
    pub source_file: String,
    pub chunk_index: i64,
    pub score: f32,
}

impl QdrantVectorClient {
    pub fn new(url: &str, dimension: i64) -> anyhow::Result<Self> {
        let client = Qdrant::from_url(url)
            .build()
            .context("Failed to connect to Qdrant")?;
        Ok(Self {
            client,
            dimension: dimension as u64,
        })
    }

    // ── Collection management ──────────────────────────────────────

    /// Ensure a collection exists (create if missing).
    pub async fn ensure_collection(&self, collection_name: &str) -> anyhow::Result<()> {
        let exists = self
            .client
            .collection_exists(collection_name)
            .await
            .context("Qdrant: failed to check collection")?;

        if !exists {
            self.client
                .create_collection(
                    CreateCollectionBuilder::new(collection_name)
                        .vectors_config(VectorParamsBuilder::new(self.dimension, Distance::Cosine)),
                )
                .await
                .context("Qdrant: failed to create collection")?;
            tracing::info!("Created Qdrant collection '{collection_name}'");
        }
        Ok(())
    }

    // ── Insert ─────────────────────────────────────────────────────

    pub async fn insert(
        &self,
        collection_name: &str,
        chunks: Vec<DocumentChunk>,
    ) -> anyhow::Result<usize> {
        let count = chunks.len();

        let points: Vec<PointStruct> = chunks
            .into_iter()
            .map(|c| {
                let payload: qdrant_client::Payload = serde_json::json!({
                    "text": c.text,
                    "source_file": c.source_file,
                    "chunk_index": c.chunk_index,
                })
                .try_into()
                .expect("valid JSON payload");

                PointStruct::new(uuid::Uuid::new_v4().to_string(), c.embedding, payload)
            })
            .collect();

        self.client
            .upsert_points(UpsertPointsBuilder::new(collection_name, points))
            .await
            .context("Qdrant: failed to insert")?;

        Ok(count)
    }

    // ── Search ─────────────────────────────────────────────────────

    pub async fn search(
        &self,
        collection_name: &str,
        embedding: Vec<f32>,
        limit: i64,
    ) -> anyhow::Result<Vec<SearchResult>> {
        let response = self
            .client
            .query(
                QueryPointsBuilder::new(collection_name)
                    .query(embedding)
                    .limit(limit as u64)
                    .with_payload(true),
            )
            .await
            .context("Qdrant: failed to search")?;

        let results = response
            .result
            .into_iter()
            .map(|point| {
                let text = extract_string(&point.payload, "text");
                let source_file = extract_string(&point.payload, "source_file");
                let chunk_index = extract_integer(&point.payload, "chunk_index");

                SearchResult {
                    text,
                    source_file,
                    chunk_index,
                    score: point.score,
                }
            })
            .collect();

        Ok(results)
    }
}

fn extract_string(
    payload: &std::collections::HashMap<String, qdrant_client::qdrant::Value>,
    key: &str,
) -> String {
    payload
        .get(key)
        .and_then(|v| match &v.kind {
            Some(Kind::StringValue(s)) => Some(s.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

fn extract_integer(
    payload: &std::collections::HashMap<String, qdrant_client::qdrant::Value>,
    key: &str,
) -> i64 {
    payload
        .get(key)
        .and_then(|v| match &v.kind {
            Some(Kind::IntegerValue(n)) => Some(*n),
            _ => None,
        })
        .unwrap_or(0)
}
