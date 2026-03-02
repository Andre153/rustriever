use std::io::{self, BufRead, Write};
use std::time::Instant;

use clap::Parser;
use colored::Colorize;
use futures_util::StreamExt;
use serde::Deserialize;

use rustriever::config::Config;
use rustriever::services::embeddings::{EmbeddingClient, InputType};
use rustriever::services::llm::LlmClient;
use rustriever::services::qdrant::QdrantVectorClient;

// ── CLI args ────────────────────────────────────────────────────────

#[derive(Parser)]
#[command(name = "rustriever", about = "Interactive RAG CLI")]
struct Args {
    /// Start in RAG mode with this Qdrant collection
    #[arg(short, long)]
    collection: Option<String>,

    /// Number of chunks to retrieve in RAG mode
    #[arg(short, long, default_value = "5")]
    limit: i64,
}

// ── Mode enum ───────────────────────────────────────────────────────

enum Mode {
    Chat,
    Rag { collection: String, limit: i64 },
}

impl std::fmt::Display for Mode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Mode::Chat => write!(f, "chat"),
            Mode::Rag { collection, limit } => {
                write!(f, "rag({collection}, top-{limit})")
            }
        }
    }
}

// ── SSE parsing types ───────────────────────────────────────────────

#[derive(Deserialize)]
struct SseChunk {
    choices: Vec<SseChoice>,
}

#[derive(Deserialize)]
struct SseChoice {
    delta: SseDelta,
}

#[derive(Deserialize)]
struct SseDelta {
    content: Option<String>,
}

// ── Main ────────────────────────────────────────────────────────────

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let config = Config::from_env().expect("Failed to load config");

    // Initialize service clients (no DB, no HTTP server)
    let llm = LlmClient::new(config.clone());

    let embedding = EmbeddingClient::new(&config.cohere_api_key, &config.embedding_model);

    let qdrant = QdrantVectorClient::new(&config.qdrant_url, config.embedding_dimension)
        .expect("Failed to create Qdrant client");

    let mut mode = match args.collection {
        Some(col) => Mode::Rag {
            collection: col,
            limit: args.limit,
        },
        None => Mode::Chat,
    };

    print_banner(&config, &mode);

    let stdin = io::stdin();
    let mut reader = stdin.lock();

    loop {
        // Prompt
        print!(
            "\n{} ",
            format!("[{}]>", mode).bold().cyan()
        );
        io::stdout().flush()?;

        let mut input = String::new();
        let bytes = reader.read_line(&mut input)?;
        if bytes == 0 {
            // EOF
            break;
        }

        let input = input.trim();
        if input.is_empty() {
            continue;
        }

        // Slash commands
        if input.starts_with('/') {
            match handle_command(input, &mut mode) {
                CommandResult::Continue => continue,
                CommandResult::Quit => break,
            }
        }

        // Process message
        let start = Instant::now();
        match &mode {
            Mode::Chat => {
                if let Err(e) = stream_chat(&llm, input, start).await {
                    eprintln!("{}", format!("Error: {e}").red());
                }
            }
            Mode::Rag { collection, limit } => {
                if let Err(e) =
                    stream_rag(&llm, &embedding, &qdrant, input, collection, *limit, start).await
                {
                    eprintln!("{}", format!("Error: {e}").red());
                }
            }
        }
    }

    println!("\nGoodbye!");
    Ok(())
}

// ── Banner ──────────────────────────────────────────────────────────

fn print_banner(config: &Config, mode: &Mode) {
    println!(
        "{}",
        "╔══════════════════════════════════════╗".bold().cyan()
    );
    println!(
        "{}",
        "║         rustriever CLI               ║".bold().cyan()
    );
    println!(
        "{}",
        "╚══════════════════════════════════════╝".bold().cyan()
    );
    println!("  model:  {}", config.llm_model.green());
    println!("  qdrant: {}", config.qdrant_url.dimmed());
    println!("  mode:   {}", format!("{mode}").yellow());
    println!(
        "\n  Type {} for commands, {} to exit.",
        "/help".bold(),
        "/quit".bold()
    );
}

// ── Slash commands ──────────────────────────────────────────────────

enum CommandResult {
    Continue,
    Quit,
}

fn handle_command(input: &str, mode: &mut Mode) -> CommandResult {
    let parts: Vec<&str> = input.splitn(3, ' ').collect();
    let cmd = parts[0];

    match cmd {
        "/help" => {
            println!("{}", "Commands:".bold());
            println!("  /help              Show this help");
            println!("  /chat              Switch to plain chat mode");
            println!("  /rag <collection>  Switch to RAG mode with the given collection");
            println!("  /limit <n>         Set number of RAG chunks to retrieve");
            println!("  /quit              Exit the CLI");
        }
        "/chat" => {
            *mode = Mode::Chat;
            println!("Switched to {} mode.", "chat".yellow());
        }
        "/rag" => {
            if parts.len() < 2 {
                eprintln!("{}", "Usage: /rag <collection>".red());
                return CommandResult::Continue;
            }
            let collection = parts[1].to_string();
            let limit = match mode {
                Mode::Rag { limit, .. } => *limit,
                _ => 5,
            };
            println!(
                "Switched to {} mode → collection={}",
                "rag".yellow(),
                collection.green()
            );
            *mode = Mode::Rag { collection, limit };
        }
        "/limit" => {
            if parts.len() < 2 {
                eprintln!("{}", "Usage: /limit <n>".red());
                return CommandResult::Continue;
            }
            match parts[1].parse::<i64>() {
                Ok(n) if n > 0 => match mode {
                    Mode::Rag { limit, .. } => {
                        *limit = n;
                        println!("RAG limit set to {}", n.to_string().green());
                    }
                    Mode::Chat => {
                        eprintln!("{}", "Not in RAG mode. Use /rag <collection> first.".red());
                    }
                },
                _ => eprintln!("{}", "Limit must be a positive integer.".red()),
            }
        }
        "/quit" | "/exit" | "/q" => return CommandResult::Quit,
        _ => {
            eprintln!("{}", format!("Unknown command: {cmd}").red());
        }
    }

    CommandResult::Continue
}

// ── Plain chat streaming ────────────────────────────────────────────

async fn stream_chat(llm: &LlmClient, message: &str, start: Instant) -> anyhow::Result<()> {
    let response = llm.chat_stream(message).await?;
    let ttft = stream_sse_response(response, start).await?;
    print_timing(ttft, start.elapsed());
    Ok(())
}

// ── RAG streaming ───────────────────────────────────────────────────

async fn stream_rag(
    llm: &LlmClient,
    embedding: &EmbeddingClient,
    qdrant: &QdrantVectorClient,
    message: &str,
    collection: &str,
    limit: i64,
    start: Instant,
) -> anyhow::Result<()> {
    if !embedding.is_configured() {
        anyhow::bail!("Embedding client not configured. Set COHERE_API_KEY.");
    }

    // 1. Embed query
    let embs = embedding
        .embed(&[message.to_string()], InputType::SearchQuery)
        .await?;
    let query_embedding = embs
        .into_iter()
        .next()
        .ok_or_else(|| anyhow::anyhow!("No embedding returned for query"))?;

    // 2. Search Qdrant
    let hits = qdrant.search(collection, query_embedding, limit).await?;

    if hits.is_empty() {
        println!(
            "{}",
            format!("No documents found in collection '{collection}'.").yellow()
        );
        return Ok(());
    }

    // 3. Print sources
    println!("\n{}", "Sources:".bold().dimmed());
    for (i, hit) in hits.iter().enumerate() {
        println!(
            "  {}. {} {}",
            i + 1,
            hit.source_file.green(),
            format!("(score: {:.4})", hit.score).dimmed()
        );
    }
    println!();

    // 4. Build system prompt (same format as handlers/chat.rs)
    let context = hits
        .iter()
        .enumerate()
        .map(|(i, h)| format!("[Source {} — {}]\n{}", i + 1, h.source_file, h.text))
        .collect::<Vec<_>>()
        .join("\n\n");

    let system_prompt = format!(
        "Answer the question directly and concisely using only the context below. \
         Do not mention or cite sources in your answer.\n\n\
         ---\n{context}\n---"
    );

    // 5. Stream LLM response
    let response = llm
        .chat_stream_with_system(&system_prompt, message)
        .await?;
    let ttft = stream_sse_response(response, start).await?;
    print_timing(ttft, start.elapsed());
    Ok(())
}

// ── SSE stream parser ───────────────────────────────────────────────

/// Consume an SSE byte stream, parse `data:` lines, print tokens to stdout.
/// Returns the time-to-first-token duration.
async fn stream_sse_response(
    response: reqwest::Response,
    start: Instant,
) -> anyhow::Result<std::time::Duration> {
    let mut stream = response.bytes_stream();
    let mut buffer = String::new();
    let mut ttft = None;

    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        let text = String::from_utf8_lossy(&chunk);
        buffer.push_str(&text);

        // Process complete lines
        while let Some(newline_pos) = buffer.find('\n') {
            let line = buffer[..newline_pos].to_string();
            buffer = buffer[newline_pos + 1..].to_string();

            let line = line.trim();
            if line.is_empty() || line.starts_with("event:") {
                continue;
            }

            if let Some(data) = line.strip_prefix("data:") {
                let data = data.trim();
                if data == "[DONE]" {
                    continue;
                }

                if let Ok(chunk) = serde_json::from_str::<SseChunk>(data) {
                    for choice in &chunk.choices {
                        if let Some(content) = &choice.delta.content {
                            if ttft.is_none() {
                                ttft = Some(start.elapsed());
                            }
                            print!("{content}");
                            io::stdout().flush().ok();
                        }
                    }
                }
            }
        }
    }

    println!(); // Newline after streamed response
    Ok(ttft.unwrap_or_else(|| start.elapsed()))
}

fn print_timing(ttft: std::time::Duration, total: std::time::Duration) {
    println!(
        "{}",
        format!(
            "  [TTFT: {:.0?} | Total: {:.0?}]",
            ttft, total
        )
        .dimmed()
    );
}
