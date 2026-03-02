<div align="center">

# Rustriever

**A high-performance RAG system built in Rust.**

Chunk, embed, store, and query your documents — then stream grounded LLM answers in real time.

<br/>

<img src="https://img.shields.io/badge/Rust-000000?style=for-the-badge&logo=rust&logoColor=white" alt="Rust"/>
<img src="https://img.shields.io/badge/Actix--web-000000?style=for-the-badge&logo=rust&logoColor=white" alt="Actix-web"/>
<img src="https://img.shields.io/badge/Groq-F55036?style=for-the-badge&logo=groq&logoColor=white" alt="Groq"/>
<img src="https://img.shields.io/badge/Cohere-39594D?style=for-the-badge&logo=cohere&logoColor=white" alt="Cohere"/>
<img src="https://img.shields.io/badge/Qdrant-DC244C?style=for-the-badge&logo=qdrant&logoColor=white" alt="Qdrant"/>
<img src="https://img.shields.io/badge/PostgreSQL-4169E1?style=for-the-badge&logo=postgresql&logoColor=white" alt="PostgreSQL"/>
<img src="https://img.shields.io/badge/Docker-2496ED?style=for-the-badge&logo=docker&logoColor=white" alt="Docker"/>
<img src="https://img.shields.io/badge/Swagger_UI-85EA2D?style=for-the-badge&logo=swagger&logoColor=black" alt="Swagger"/>
<img src="https://img.shields.io/badge/Tokio-463E52?style=for-the-badge&logo=rust&logoColor=white" alt="Tokio"/>

</div>

---

## Overview

Rustriever is a complete Retrieval-Augmented Generation system written in Rust. It ships as two binaries that share a common library:

- **`rustriever-server`** — A production-ready REST API built on Actix-web. Handles document ingestion, semantic search, JWT auth, and streaming LLM responses over SSE.
- **`rustriever`** — An interactive CLI REPL for chatting and querying your Qdrant collections directly from the terminal, no server required.

The entire pipeline — upload, chunk, embed, store, search, generate — runs in a single async Rust process with no Python dependencies.

---

## Features

- **Full RAG pipeline** — upload, chunk, embed, store, search, and stream answers from one binary
- **Two API keys to get started** — [Groq](https://groq.com) for LLM completions, [Cohere](https://cohere.com) for embeddings
- **SSE streaming** — tokens stream to the client as they are generated; sources are delivered as a leading SSE event before generation begins
- **Cohere Embed v3** — asymmetric encoding with separate `search_document` and `search_query` input types for higher retrieval accuracy
- **Concurrent ingestion** — ZIP archives are unpacked and processed across 8 parallel workers with batched Cohere calls (100 chunks/batch) and batched Qdrant inserts (50 chunks/batch)
- **Qdrant HNSW search** — cosine similarity with approximate nearest neighbor indexing
- **JWT auth + Argon2id** — stateless authentication with secure password hashing
- **Interactive Swagger UI** — auto-generated OpenAPI 3.0 docs at `/swagger-ui/`
- **Built-in chat frontend** — a minimal SSE-powered UI at `/static/chat.html` for testing RAG and plain chat
- **Interactive CLI REPL** — switch between plain chat and RAG mode, change collections, and adjust retrieval limits at runtime

---

## Architecture

```
┌──────────────┐       ┌──────────────────────────────────────────────────┐
│              │  SSE  │                  Rustriever                      │
│  Client /    │◄─────►│                                                  │
│  Frontend    │       │  ┌──────────┐  ┌────────────┐  ┌──────────────┐  │
│              │       │  │ Actix-web│  │  Cohere    │  │    Groq      │  │
└──────────────┘       │  │  Router  │─►│ Embeddings │  │  LLM Client  │  │
                       │  └──────────┘  └──────┬─────┘  └──────┬───────┘  │
                       │                       │               │          │
                       │       ┌───────────────▼───────────────┘          │
                       │       │                                          │
                       │  ┌────▼────────┐  ┌──────────────┐               │
                       │  │   Qdrant    │  │  PostgreSQL  │               │
                       │  │ HNSW Index  │  │  Users/Auth  │               │
                       │  └─────────────┘  └──────────────┘               │
                       └──────────────────────────────────────────────────┘
```

---

## Quick Start

### Prerequisites

- **Rust 1.70+** — install via [rustup](https://rustup.rs/)
- **Docker & Docker Compose** — for PostgreSQL and Qdrant
- **Groq API key** — [console.groq.com](https://console.groq.com/)
- **Cohere API key** — [dashboard.cohere.com](https://dashboard.cohere.com/)

### 1. Clone and configure

```bash
git clone https://github.com/your-org/rustriever
cd rustriever
cp .env.example .env
```

Edit `.env` with your credentials:

```env
# ── Required ──────────────────────────────────────────────
GROQ_API_KEY=gsk_your-groq-key-here
COHERE_API_KEY=your-cohere-key-here

# ── Infrastructure (defaults work with docker-compose) ────
DATABASE_URL=postgres://rustriever:rustriever@localhost:5432/rustriever
JWT_SECRET=change-me-to-a-long-random-string
QDRANT_URL=http://localhost:6334

# ── Embedding model ───────────────────────────────────────
EMBEDDING_MODEL=embed-english-light-v3.0
EMBEDDING_DIMENSION=384
```

> The CLI only requires `GROQ_API_KEY` (plus `COHERE_API_KEY` for RAG mode). `DATABASE_URL` and `JWT_SECRET` are only needed by the server.

### 2. Start infrastructure

```bash
docker compose up -d
```

Starts **PostgreSQL 16** and **Qdrant 1.13**.

### 3. Build and run

**API server:**

```bash
cargo run --bin rustriever-server
```

The server starts at `http://127.0.0.1:8080`. Database migrations run automatically on first boot.

**CLI REPL:**

```bash
cargo run --bin rustriever                          # Plain chat mode
cargo run --bin rustriever -- --collection docs     # Start in RAG mode
```

### 4. Try it out

- **Chat UI** → [http://localhost:8080/static/chat.html](http://localhost:8080/static/chat.html)
- **Swagger UI** → [http://localhost:8080/swagger-ui/](http://localhost:8080/swagger-ui/)

---

## CLI REPL

The CLI provides an interactive shell for chatting and querying Qdrant collections without running the full server.

```
Commands:
  /chat               Switch to plain chat mode
  /rag <collection>   Switch to RAG mode using the given collection
  /limit <n>          Set number of retrieved chunks (default: 5)
  /help               Show available commands
  /quit               Exit
```

---

## RAG Pipeline

### Ingestion

```
File upload (up to 2 GB, streamed to disk)
  → Text extraction (PDF via pdf-extract / TXT via UTF-8)
  → ZIP? Unpack and process entries concurrently (8 workers)
  → Word-level chunking (configurable size + overlap)
  → Batch embed via Cohere (100 chunks/call, input_type=search_document)
  → Batch insert into Qdrant (50 chunks/insert)
```

### Query

```
User question
  → Embed query via Cohere (input_type=search_query)
  → Qdrant HNSW search (top-K, cosine similarity)
  → Inject retrieved chunks as system context
  → Stream LLM answer via SSE (Groq)
  → Sources emitted as leading "event: sources" SSE event
```

---

## API Reference

All endpoints are under `/api/v1`.

### Documents

| Method | Endpoint | Description |
|--------|----------|-------------|
| `POST` | `/documents/upload` | Upload `.txt`, `.pdf`, or `.zip` — chunks, embeds, stores in Qdrant |
| `POST` | `/documents/search` | Semantic search across embedded documents |

### Chat

| Method | Endpoint | Description |
|--------|----------|-------------|
| `POST` | `/chat` | Single-turn LLM completion |
| `POST` | `/chat/stream` | SSE-streamed LLM completion |
| `POST` | `/chat-rag` | RAG: retrieve context then generate answer |
| `POST` | `/chat-rag/stream` | SSE-streamed RAG (sources event + LLM tokens) |

### Users

| Method | Endpoint | Description |
|--------|----------|-------------|
| `POST` | `/users/register` | Create account (Argon2id-hashed password) |
| `POST` | `/users/login` | Get a JWT bearer token |
| `GET`  | `/users/me` | Current user profile (requires Bearer token) |

### Health

| Method | Endpoint | Description |
|--------|----------|-------------|
| `GET`  | `/health` | Liveness check |

> Full request/response schemas with examples are in the interactive **[Swagger UI](http://localhost:8080/swagger-ui/)**.

---

## Configuration

| Variable | Description | Default |
|----------|-------------|---------|
| `GROQ_API_KEY` | Groq API key for LLM completions | *required* |
| `COHERE_API_KEY` | Cohere API key for embeddings | *required* |
| `DATABASE_URL` | PostgreSQL connection string | *required (server)* |
| `JWT_SECRET` | Secret for signing JWT tokens | *required (server)* |
| `QDRANT_URL` | Qdrant gRPC endpoint | `http://localhost:6334` |
| `LLM_MODEL` | Groq model for chat completions | `openai/gpt-oss-20b` |
| `EMBEDDING_MODEL` | Cohere embedding model name | `embed-english-light-v3.0` |
| `EMBEDDING_DIMENSION` | Vector dimensionality (must match model) | `384` |
| `CHUNK_SIZE` | Words per chunk | `500` |
| `CHUNK_OVERLAP` | Overlap words between consecutive chunks | `50` |
| `HOST` | Server bind address | `127.0.0.1` |
| `PORT` | Server port | `8080` |
| `RUST_LOG` | Log level | `info` |

---

## Project Structure

```
src/
├── bin/
│   ├── server.rs           # API server entry point
│   └── cli.rs              # Interactive REPL entry point
├── lib.rs                  # Shared library re-exports
├── config.rs               # Env-based config via serde + envy
├── routes.rs               # Route registration (public + JWT-protected)
├── errors.rs               # Unified AppError → HTTP response mapping
├── handlers/
│   ├── chat.rs             # /chat, /chat/stream, /chat-rag, /chat-rag/stream
│   ├── documents.rs        # /documents/upload, /documents/search
│   ├── users.rs            # /users/register, /users/login, /users/me
│   └── health.rs           # /health
├── schemas/
│   ├── requests.rs         # Validated request DTOs (serde + validator)
│   └── responses.rs        # Response DTOs with utoipa OpenAPI schemas
├── services/
│   ├── llm.rs              # Groq LLM client (sync + SSE streaming)
│   ├── embeddings.rs       # Cohere Embed v3 client
│   ├── qdrant.rs           # Qdrant vector DB client
│   ├── document.rs         # Text extraction, ZIP unpacking, chunking
│   └── password.rs         # Argon2id hashing & verification
├── middleware/
│   └── auth.rs             # JWT decode + Claims injection
└── db/
    ├── models.rs           # SQLx row types
    └── repositories/
        └── users.rs        # User CRUD queries

migrations/                 # Auto-applied SQL migrations
static/
└── chat.html               # Built-in SSE chat + RAG frontend
docker-compose.yml          # PostgreSQL 16 + Qdrant 1.13
```

---

## Tech Stack

| Layer | Technology | Role |
|-------|-----------|------|
| **Runtime** | Rust + Tokio + Actix-web 4 | Async web server |
| **LLM** | Groq (`openai/gpt-oss-20b`) | Chat completions + SSE streaming |
| **Embeddings** | Cohere Embed v3 | Asymmetric document + query vectorization |
| **Vector DB** | Qdrant 1.13 (HNSW, cosine similarity) | Approximate nearest neighbor search |
| **Database** | PostgreSQL 16 + SQLx | Users, auth, compile-time checked queries |
| **Auth** | JWT + Argon2id | Stateless auth with secure password storage |
| **Docs** | utoipa → OpenAPI 3.0 → Swagger UI | Auto-generated interactive API docs |
| **Ingestion** | pdf-extract + zip crate | PDF text extraction, ZIP archive processing |
| **Infra** | Docker Compose | One-command PostgreSQL + Qdrant setup |

---

## Development

```bash
# Run the API server
cargo run --bin rustriever-server

# Run the CLI REPL
cargo run --bin rustriever

# Debug logging
RUST_LOG=debug cargo run --bin rustriever-server

# Run tests
cargo test

# Production build
cargo build --release
```

---

## License

MIT
