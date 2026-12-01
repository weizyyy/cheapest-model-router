//! CLI entry point for `cheapest-model-router`.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::Utc;
use clap::{Parser, Subcommand};
use cmr_core::config::RouterConfig;
use cmr_server::{
    build_router,
    state::{resolve_data_dir, AppState},
};
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

const EXAMPLE_CONFIG_TOML: &str = include_str!("../../../config.example.toml");

#[derive(Debug, Parser)]
#[command(
    name = "cheapest-model-router",
    version,
    about = "Lightweight OpenRouter cheapest-provider router (OpenAI Chat, Responses, Anthropic Messages)"
)]
struct Cli {
    /// Path to TOML configuration file (defaults to `<data_dir>/config.toml` if present).
    #[arg(short, long, global = true, env = "CMR_CONFIG")]
    config: Option<PathBuf>,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Start the HTTP proxy server, background price-index sync, harness scanner, and Web UI (default).
    Serve {
        /// Override listen address (`host:port`, e.g. `127.0.0.1:18420`).
        #[arg(short, long, env = "CMR_LISTEN")]
        listen: Option<String>,
    },
    /// Scan local coding/work harnesses (`claude_code`, `codex`, `deepseek_harness`, `cline`, etc.)
    /// and print observed per-model `(r = output/input, c = cached/input)` ratios.
    ScanHarnesses,
    /// Query live OpenRouter endpoint quotes + local harness workloads and print current UTC rankings.
    Rank {
        /// Optional model slug or name filter (e.g. `deepseek/deepseek-v3.2` or `deepseek`).
        model: Option<String>,
    },
    /// Write an annotated example `config.toml` to the specified path.
    InitConfig {
        #[arg(default_value = "config.toml")]
        output: PathBuf,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,cmr_server=info,cmr_core=info")),
        )
        .init();

    let cli = Cli::parse();
    let (mut cfg, resolved_cfg_path) = load_config(cli.config)?;

    match cli.command.unwrap_or(Commands::Serve { listen: None }) {
        Commands::Serve { listen } => {
            if let Some(addr) = listen {
                cfg.server.listen_addr = addr;
            }
            run_server(cfg, resolved_cfg_path).await
        }
        Commands::ScanHarnesses => {
            let state = AppState::new(cfg, resolved_cfg_path)?;
            let _ = state.ensure_model_index(false).await;
            let report = state.refresh_harness_workloads();
            println!(
                "Scanned local harnesses (total records: {}):",
                report.total_records
            );
            for (h, cnt) in &report.records_by_harness {
                println!("  - {h:<18}: {cnt} turns");
            }
            println!("\nObserved per-model workload ratios:");
            let mut models: Vec<_> = report.by_model.values().collect();
            models.sort_by_key(|a| std::cmp::Reverse(a.total_input_tokens));
            for m in models {
                println!(
                    "  * {:<40} | reqs: {:>5} | r (out/in): {:>6.2}% | c (cache/in): {:>6.2}%",
                    m.model_id,
                    m.request_count,
                    m.output_ratio().unwrap_or(0.0) * 100.0,
                    m.cache_hit_ratio().unwrap_or(0.0) * 100.0,
                );
            }
            Ok(())
        }
        Commands::Rank { model } => {
            let state = AppState::new(cfg, resolved_cfg_path)?;
            let _ = state.ensure_model_index(false).await;
            state.refresh_harness_workloads();
            if let Some(ref q) = model {
                state.hydrate_matching_models(q, 15).await?;
            } else {
                state.refresh_catalog().await?;
            }
            let mut eng = state.engine.write().expect("engine lock");
            let pools = eng.all_pools_snapshot(Utc::now());
            for p in pools {
                if let Some(ref q) = model {
                    if !p
                        .model_id
                        .to_ascii_lowercase()
                        .contains(&q.to_ascii_lowercase())
                        && !p
                            .model_name
                            .to_ascii_lowercase()
                            .contains(&q.to_ascii_lowercase())
                    {
                        continue;
                    }
                }
                println!(
                    "{} ({}) | r={:.2}%, c={:.2}% ({:?}) | order={:?}",
                    p.model_name,
                    p.model_id,
                    p.workload.r * 100.0,
                    p.workload.target_cache_ratio * 100.0,
                    p.workload.source,
                    p.active_order
                );
                for offer in p.all_offers.iter().take(3) {
                    println!(
                        "    #{} {:<28} ${:.4}/1M total (MPI ${:.4}) | in=${} cache=${} out=${}",
                        offer.price_rank,
                        offer.quote.endpoint.tag,
                        offer.cost_per_1m_total_tokens,
                        offer.mpi_cost_per_1m_input,
                        offer.quote.input,
                        offer.quote.cached,
                        offer.quote.output
                    );
                }
            }
            Ok(())
        }
        Commands::InitConfig { output } => {
            if let Some(parent) = output.parent().filter(|p| !p.as_os_str().is_empty()) {
                fs::create_dir_all(parent)
                    .with_context(|| format!("Failed to create directory {}", parent.display()))?;
            }
            fs::write(&output, EXAMPLE_CONFIG_TOML)
                .with_context(|| format!("Failed to write {}", output.display()))?;
            println!(
                "Wrote annotated default configuration to {}",
                output.display()
            );
            Ok(())
        }
    }
}

fn load_config(explicit_path: Option<PathBuf>) -> Result<(RouterConfig, Option<PathBuf>)> {
    if let Some(path) = explicit_path {
        let raw = fs::read_to_string(&path)
            .with_context(|| format!("Could not read config file {}", path.display()))?;
        let cfg: RouterConfig =
            toml::from_str(&raw).with_context(|| format!("Invalid TOML in {}", path.display()))?;
        return Ok((cfg, Some(path)));
    }

    let default_cfg = RouterConfig::default();
    let candidate = resolve_data_dir(&default_cfg).join("config.toml");
    if candidate.is_file() {
        let raw = fs::read_to_string(&candidate)?;
        let cfg: RouterConfig = toml::from_str(&raw)?;
        return Ok((cfg, Some(candidate)));
    }
    Ok((default_cfg, Some(candidate)))
}

async fn run_server(cfg: RouterConfig, cfg_path: Option<PathBuf>) -> Result<()> {
    let listen_addr = cfg.server.listen_addr.clone();
    let cat_secs = cfg.server.catalog_refresh_secs.max(60);
    let idx_secs = cfg.server.model_index_refresh_secs.max(300);
    let scan_secs = cfg.server.harness_scan_secs.max(15);

    let state = AppState::new(cfg, cfg_path)?;

    // 1. Sync OpenRouter /models index, 2. Scan local harnesses, 3. Hydrate active models' endpoints.
    if let Err(err) = state.ensure_model_index(false).await {
        warn!("Initial OpenRouter /models index sync failed (using cache if present): {err}");
    }
    {
        let st = Arc::clone(&state);
        let _ = tokio::task::spawn_blocking(move || st.refresh_harness_workloads()).await;
    }
    if let Err(err) = state.refresh_catalog().await {
        warn!("Initial OpenRouter endpoint quote sync failed (will retry in background): {err}");
    }

    // Background periodic OpenRouter active-model endpoint refresh
    {
        let st = Arc::clone(&state);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(cat_secs));
            ticker.tick().await;
            loop {
                ticker.tick().await;
                if let Err(err) = st.refresh_catalog().await {
                    warn!("Periodic OpenRouter endpoint sync failed: {err}");
                }
            }
        });
    }

    // Background periodic OpenRouter /models directory refresh
    {
        let st = Arc::clone(&state);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(idx_secs));
            ticker.tick().await;
            loop {
                ticker.tick().await;
                if let Err(err) = st.ensure_model_index(true).await {
                    warn!("Periodic OpenRouter /models index refresh failed: {err}");
                }
            }
        });
    }

    // Background periodic BYOM harness scan
    {
        let st = Arc::clone(&state);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(scan_secs));
            ticker.tick().await;
            loop {
                ticker.tick().await;
                let s2 = Arc::clone(&st);
                let _ = tokio::task::spawn_blocking(move || s2.refresh_harness_workloads()).await;
            }
        });
    }

    let app = build_router(Arc::clone(&state));
    let listener = tokio::net::TcpListener::bind(&listen_addr)
        .await
        .with_context(|| format!("Failed to bind TCP listener on {listen_addr}"))?;

    info!("Cheapest Model Router listening on http://{listen_addr}");
    info!("  • Web Control Plane     : http://{listen_addr}/");
    info!("  • OpenAI Chat API       : http://{listen_addr}/v1/chat/completions");
    info!("  • OpenAI Responses API  : http://{listen_addr}/v1/responses");
    info!("  • Anthropic Messages API: http://{listen_addr}/v1/messages");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    info!("Shutdown signal received; stopping server gracefully...");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_config_matches_router_config_defaults() {
        let parsed: RouterConfig =
            toml::from_str(EXAMPLE_CONFIG_TOML).expect("config.example.toml must parse cleanly");
        let defaults = RouterConfig::default();
        assert_eq!(
            toml::to_string(&parsed).unwrap(),
            toml::to_string(&defaults).unwrap(),
            "config.example.toml values must stay synchronized with RouterConfig::default()"
        );
    }
}
