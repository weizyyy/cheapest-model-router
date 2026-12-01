//! Cross-platform interactive desktop popup alerts + SSE event broadcaster.
//!
//! When a 429 rate-limit escalation or cache-hit-rate anomaly fires, `notifier` immediately:
//! 1. Broadcasts the structured [`RouterAlert`] over the real-time SSE channel (consumed by
//!    both the Web Control Plane modal and the DeepSeek Harness plugin).
//! 2. Optionally pops up a lightweight native OS dialog (`System.Windows.Forms.MessageBox` on
//!    Windows, `osascript` on macOS, `zenity`/`notify-send` on Linux) so desktop users receive
//!    an immediate interactive prompt even when no browser tab is open.

use std::sync::Arc;

use chrono::Utc;
use cmr_core::router_state::{AlertAction, AlertKind, RouterAlert};
use tokio::process::Command;

use crate::state::{AdminEvent, AppState};

/// Dispatch newly emitted alerts to both SSE subscribers and native OS popup dialogs.
pub fn dispatch_alerts(state: &Arc<AppState>, alerts: Vec<RouterAlert>) {
    if alerts.is_empty() {
        return;
    }
    let os_popup_enabled = state
        .engine
        .read()
        .map(|e| e.config().server.enable_os_notifications)
        .unwrap_or(false);

    for alert in alerts {
        let _ = state.events_tx.send(AdminEvent::AlertCreated {
            alert: alert.clone(),
        });

        if os_popup_enabled {
            let state_clone = Arc::clone(state);
            tokio::spawn(async move {
                show_native_os_alert(state_clone, alert).await;
            });
        }
    }
}

async fn show_native_os_alert(state: Arc<AppState>, alert: RouterAlert) {
    let (title, body, yes_no_mode) = format_os_dialog_copy(&alert, &state.listen_url_hint);

    #[cfg(target_os = "windows")]
    {
        let buttons = if yes_no_mode { "YesNo" } else { "OKCancel" };
        let icon = match alert.kind {
            AlertKind::RateLimitEscalation { .. } => "Question",
            AlertKind::CacheHitAnomaly { .. } => "Warning",
        };
        // Pass text safely via environment variables so no string escaping / injection issues can ever occur.
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms; \
             $res = [System.Windows.Forms.MessageBox]::Show($env:CMR_ALERT_BODY, $env:CMR_ALERT_TITLE, \
             [System.Windows.Forms.MessageBoxButtons]::{buttons}, \
             [System.Windows.Forms.MessageBoxIcon]::{icon}, \
             [System.Windows.Forms.MessageBoxDefaultButton]::Button1, \
             [System.Windows.Forms.MessageBoxOptions]::DefaultDesktopOnly); \
             Write-Output $res"
        );
        let output = Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                &script,
            ])
            .env("CMR_ALERT_TITLE", &title)
            .env("CMR_ALERT_BODY", &body)
            .output()
            .await;

        match output {
            Ok(out) => {
                let choice = String::from_utf8_lossy(&out.stdout).trim().to_string();
                tracing::debug!(
                    alert_id = %alert.id,
                    choice = %choice,
                    "Windows native alert dialog closed"
                );
                handle_os_dialog_choice(&state, &alert, &choice);
            }
            Err(err) => tracing::warn!("Failed to display Windows native alert dialog: {err}"),
        }
    }

    #[cfg(target_os = "macos")]
    {
        let script = if yes_no_mode {
            "display dialog (system attribute \"CMR_ALERT_BODY\") with title (system attribute \"CMR_ALERT_TITLE\") buttons {\"Dismiss\", \"Add Provider\"} default button \"Add Provider\""
        } else {
            "display dialog (system attribute \"CMR_ALERT_BODY\") with title (system attribute \"CMR_ALERT_TITLE\") buttons {\"Restore Provider\", \"Keep Excluded\"} default button \"Keep Excluded\""
        };
        if let Ok(out) = Command::new("osascript")
            .args(["-e", script])
            .env("CMR_ALERT_TITLE", &title)
            .env("CMR_ALERT_BODY", &body)
            .output()
            .await
        {
            let text = String::from_utf8_lossy(&out.stdout);
            if text.contains("Add Provider") {
                handle_os_dialog_choice(&state, &alert, "Yes");
            } else if text.contains("Restore Provider") {
                handle_os_dialog_choice(&state, &alert, "Cancel");
            } else {
                handle_os_dialog_choice(&state, &alert, "OK");
            }
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if yes_no_mode {
            if let Ok(status) = Command::new("zenity")
                .args(["--question", "--title", &title, "--text", &body])
                .status()
                .await
            {
                handle_os_dialog_choice(
                    &state,
                    &alert,
                    if status.success() { "Yes" } else { "No" },
                );
                return;
            }
        }
        let _ = Command::new("notify-send")
            .args([&title, &body])
            .status()
            .await;
    }
}

fn format_os_dialog_copy(alert: &RouterAlert, dashboard_url: &str) -> (String, String, bool) {
    match &alert.kind {
        AlertKind::RateLimitEscalation {
            active_order,
            observed_errors,
            window_size,
            last_status_code,
            candidate_rank,
            candidate,
            active_budget_cap_usd,
        } => {
            let title = format!(
                "[Cheapest Model Router] 429 Rate Limit Alert · {}",
                alert.model_name
            );
            let cap_line = match active_budget_cap_usd {
                Some(cap) => format!(
                    "\nPeriod Budget Cap: ${:.4}/1M ({})",
                    cap,
                    if candidate.within_budget {
                        "WITHIN BUDGET"
                    } else {
                        "EXCEEDS BUDGET CAP"
                    }
                ),
                None => String::new(),
            };
            let cache_pct = candidate
                .quote
                .endpoint
                .cache_hit_rate
                .map(|c| format!("{:.1}%", c * 100.0))
                .unwrap_or_else(|| "N/A".to_string());
            let tp_str = candidate
                .quote
                .endpoint
                .throughput
                .as_ref()
                .and_then(|t| t.p50)
                .map(|s| format!("{:.0} tps", s))
                .unwrap_or_else(|| "N/A".to_string());

            let body = format!(
                "Model: {} ({})\nActive Order: [{}]\nError Rate: {}/{} requests (last HTTP {})\n\n\
                 Candidate #{candidate_rank} Lowest-Cost Provider:\n\
                 • Provider: {} ({})\n\
                 • Est. Price: ${:.4} / 1M total tokens (MPI: ${:.4})\n\
                 • Rates (In / Cache / Out): ${:.4} / ${:.4} / ${:.4}\n\
                 • Quantization: {} | Policy: {} | P50: {} | Cache Hit: {}{}\n\n\
                 Click [Yes] to add '{}' to the provider pool (`provider.order`), or [No] to keep current pool.\n\
                 Dashboard: {}",
                alert.model_name,
                alert.model_id,
                active_order.join(", "),
                observed_errors,
                window_size,
                last_status_code,
                candidate.quote.display_name(false),
                candidate.quote.endpoint.tag,
                candidate.cost_per_1m_total_tokens,
                candidate.mpi_cost_per_1m_input,
                candidate.quote.input,
                candidate.quote.cached,
                candidate.quote.output,
                candidate.quote.endpoint.quantization.as_deref().unwrap_or("unlisted"),
                candidate.quote.endpoint.privacy.as_str(),
                tp_str,
                cache_pct,
                cap_line,
                candidate.quote.endpoint.tag,
                dashboard_url
            );
            (title, body, true)
        }
        AlertKind::CacheHitAnomaly {
            evicted_tag,
            evicted_provider_name,
            trigger_detail,
            observed_cache_rate,
            expected_cache_rate,
            tolerance_pp,
            new_active_order,
            auto_promoted_tag,
            forwarding_halted,
            ..
        } => {
            let title = format!(
                "[Cheapest Model Router] Cache Hit Anomaly · {}",
                alert.model_name
            );
            let auto_line = auto_promoted_tag
                .as_deref()
                .map(|t| format!("\nAuto-promoted within budget: {t}"))
                .unwrap_or_default();
            let halt_line = if *forwarding_halted {
                "\nSTATUS: Forwarding to OpenRouter is HALTED per your policy (returning error code to harness)."
            } else {
                ""
            };
            let body = format!(
                "Provider '{}' ({}) showed abnormal prompt-cache hit rate and has been moved to the Standby Pool (备选库) after in-flight requests finished.\n\n\
                 Trigger: {}\n\
                 Observed: {:.1}% | Target: {:.1}% (Tolerance: {:.1} pp)\n\
                 New Active Order: [{}]{}{}\n\n\
                 Click [OK] (or close) to KEEP '{}' excluded in Standby Pool.\n\
                 Click [Cancel] to RESTORE '{}' back into the active pool.\n\
                 Dashboard: {}",
                evicted_provider_name,
                evicted_tag,
                trigger_detail,
                observed_cache_rate * 100.0,
                expected_cache_rate * 100.0,
                tolerance_pp,
                new_active_order.join(", "),
                auto_line,
                halt_line,
                evicted_tag,
                evicted_tag,
                dashboard_url
            );
            (title, body, false)
        }
    }
}

fn handle_os_dialog_choice(state: &Arc<AppState>, alert: &RouterAlert, choice: &str) {
    let action = match (&alert.kind, choice) {
        (AlertKind::RateLimitEscalation { .. }, "Yes") => Some(AlertAction::AcceptCandidate),
        (AlertKind::RateLimitEscalation { .. }, "No") => Some(AlertAction::DismissKeepState),
        (AlertKind::CacheHitAnomaly { .. }, "Cancel") => Some(AlertAction::RestoreEvictedProvider),
        (AlertKind::CacheHitAnomaly { .. }, "OK") => Some(AlertAction::DismissKeepState),
        _ => None,
    };
    let Some(act) = action else {
        return;
    };
    let updated = {
        let Ok(mut engine) = state.engine.write() else {
            return;
        };
        // Only apply if not already resolved in the Web UI / DSH plugin while dialog was open.
        if engine
            .alerts()
            .iter()
            .any(|a| a.id == alert.id && a.resolved)
        {
            return;
        }
        engine.apply_alert_action(&alert.id, act, Utc::now()).ok()
    };
    if let Some(resolved_alert) = updated {
        let _ = state.events_tx.send(AdminEvent::AlertUpdated {
            alert: resolved_alert,
        });
        let _ = state.events_tx.send(AdminEvent::PoolsChanged);
    }
}
