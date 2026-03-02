# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project Overview

Rustriever is a high-performance RAG (Retrieval-Augmented Generation) system in Rust. It provides two binaries: a web API server (Actix-web) and an interactive CLI REPL. Both share a common library with embedding service (Cohere), vector DB (Qdrant via gRPC), LLM client (Groq), and PostgreSQL auth.

## Build & Development Commands

```bash
cargo build                              # Dev build (both binaries)
cargo build --release                    # Release build
cargo run --bin rustriever-server        # Run the API server
cargo run --bin rustriever               # Run the CLI REPL
cargo run --bin rustriever -- --collection docs  # CLI in RAG mode
RUST_LOG=debug cargo run --bin rustriever-server # Server with debug logging
cargo test                               # Run tests
docker compose up -d                     # Start PostgreSQL 16 + Qdrant 1.13
docker compose down                      # Stop infrastructure
```

Setup: copy `.env.example` to `.env` and set `DATABASE_URL`, `JWT_SECRET`, `GROQ_API_KEY`, `COHERE_API_KEY`.

The CLI only requires `GROQ_API_KEY` (and `COHERE_API_KEY` for RAG mode). `DATABASE_URL` and `JWT_SECRET` are only needed by the server.

## Architecture

**Binaries:**
- **`src/bin/server.rs`** — Actix-web API server (requires DB, full env config).
- **`src/bin/cli.rs`** — Interactive REPL with chat and RAG modes (no DB needed). Supports `/help`, `/chat`, `/rag <collection>`, `/limit <n>`, `/quit` commands.

**Library (`src/lib.rs`):** Re-exports all modules so both binaries share code.

**Request flow (server):** Actix-web routes → handlers → services → external APIs/DB

- **`src/handlers/`** — Request handlers for chat, documents, users, health. All under `/api/v1`.
- **`src/services/`** — Business logic clients: `llm.rs` (Groq), `embeddings.rs` (Cohere), `qdrant.rs` (vector DB), `document.rs` (text extraction + chunking), `password.rs` (Argon2id).
- **`src/middleware/auth.rs`** — JWT validation, injects Claims into request extensions.
- **`src/db/`** — SQLx PostgreSQL pool, migrations (compile-time checked queries), user repository.
- **`src/schemas/`** — Request DTOs (with `validator` crate validation) and response DTOs (with `utoipa` OpenAPI derives).
- **`src/errors.rs`** — Unified `AppError` enum that maps to HTTP status codes.
- **`src/config.rs`** — Environment-based config loaded via `envy` (serde deserialization from env vars).
- **`src/routes.rs`** — Route registration; public routes vs JWT-protected routes.

**RAG pipeline:** User query → Cohere embed (input_type=search_query) → Qdrant HNSW cosine search → inject top-K chunks as system context → stream LLM response via SSE.

**Document ingestion:** Upload (stream-to-disk, max 2GB) → text extraction (PDF/TXT) → ZIP concurrent unpack (8 workers) → word-level chunking (configurable size/overlap) → batch embed via Cohere (100/batch, input_type=search_document) → batch insert into Qdrant (50/batch).

## Key Implementation Details

- `server.rs` redirects stdout to `/dev/null` to silence `pdf-extract` debug output; tracing uses stderr.
- SSE streaming: sources sent as `event: sources`, then LLM tokens stream as data events.
- Cohere Embed v3 uses asymmetric encoding (`search_document` for ingestion, `search_query` for retrieval).
- SQLx migrations run automatically on boot via `sqlx migrate!()`.
- OpenAPI/Swagger UI auto-generated at `/swagger-ui/` via `utoipa`.
