//! Phase 3 real benchmark CLI runner for QuickWrite.
//!
//! Reads the fixed >= 15-case developer fixture suite (`benchmarks/cases.json`), runs every case
//! through the exact production `run_transform_pipeline` + `OpenAiCompatProvider`, measures real
//! p50/p95 latency, verifies 100% deterministic code/URL/inline-code preservation and 0%
//! conversational preambles, and optionally writes a Markdown report.
//!
//! Secret handling:
//! - Reads API key from `QUICKWRITE_API_KEY` / `GROQ_API_KEY` env var (for ephemeral CLI runs)
//!   or directly from GNOME Keyring (`Oo7SecretStore`) via `provider_api_key`.
//! - Supports `--set-keyring` to store the key from `QUICKWRITE_API_KEY` or interactive stdin
//!   directly into GNOME Keyring without ever writing it to disk or logs.

use std::env;
use std::fs;
use std::io::{self, BufRead};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use quickwrite_core::config::{
    DEFAULT_MAX_CHARS, DEFAULT_PROVIDER_BASE_URL, DEFAULT_TIMEOUT_MS, ProviderConfig, ProviderKind,
};
use quickwrite_core::core::Operation;
use quickwrite_core::providers::prompts::detect_conversational_preamble;
use quickwrite_core::providers::{OpenAiCompatProvider, run_transform_pipeline};
use quickwrite_core::secrets::{
    BoxFuture, Oo7SecretStore, PROVIDER_API_KEY_NAME, SecretError, SecretStore,
};
use serde::Deserialize;
use tokio_util::sync::CancellationToken;

const EMBEDDED_CASES_JSON: &str = include_str!("../benchmarks/cases.json");
const DEFAULT_MODELS: &str = "openai/gpt-oss-120b,qwen/qwen3.8-27b,openai/gpt-oss-20b";

#[derive(Debug, Deserialize)]
struct BenchmarkCase {
    id: String,
    operation: Operation,
    expected_lang: String,
    description: String,
    input: String,
}

struct EphemeralKeyStore {
    api_key: String,
}

impl SecretStore for EphemeralKeyStore {
    fn set_secret<'a>(
        &'a self,
        _key: &'a str,
        _value: &'a str,
    ) -> BoxFuture<'a, Result<(), SecretError>> {
        Box::pin(async { Err(SecretError::Backend("read-only ephemeral store".to_owned())) })
    }

    fn get_secret<'a>(
        &'a self,
        key: &'a str,
    ) -> BoxFuture<'a, Result<Option<String>, SecretError>> {
        let matched = key == PROVIDER_API_KEY_NAME;
        let val = self.api_key.clone();
        Box::pin(async move { Ok(if matched { Some(val) } else { None }) })
    }

    fn delete_secret<'a>(&'a self, _key: &'a str) -> BoxFuture<'a, Result<(), SecretError>> {
        Box::pin(async { Err(SecretError::Backend("read-only ephemeral store".to_owned())) })
    }
}

struct CliArgs {
    base_url: String,
    provider_name: String,
    models: Vec<String>,
    delay_ms: u64,
    timeout_ms: u64,
    only_ids: Option<Vec<String>>,
    report_out: Option<PathBuf>,
    set_keyring: bool,
    check_keyring: bool,
    list_models: bool,
}

fn parse_args() -> Result<CliArgs, String> {
    let mut args = env::args().skip(1);
    let mut base_url = DEFAULT_PROVIDER_BASE_URL.to_owned();
    let mut provider_name = "Groq".to_owned();
    let mut models_raw = DEFAULT_MODELS.to_owned();
    let mut delay_ms = 3_000u64;
    let mut timeout_ms = DEFAULT_TIMEOUT_MS;
    let mut only_ids = None;
    let mut report_out = None;
    let mut set_keyring = false;
    let mut check_keyring = false;
    let mut list_models = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--base-url" => {
                base_url = args
                    .next()
                    .ok_or_else(|| "--base-url requires a value".to_owned())?;
            }
            "--name" => {
                provider_name = args
                    .next()
                    .ok_or_else(|| "--name requires a value".to_owned())?;
            }
            "--models" => {
                models_raw = args
                    .next()
                    .ok_or_else(|| "--models requires a comma-separated list".to_owned())?;
            }
            "--delay-ms" => {
                let raw = args
                    .next()
                    .ok_or_else(|| "--delay-ms requires a number".to_owned())?;
                delay_ms = raw
                    .parse::<u64>()
                    .map_err(|e| format!("invalid --delay-ms '{raw}': {e}"))?;
            }
            "--timeout-ms" => {
                let raw = args
                    .next()
                    .ok_or_else(|| "--timeout-ms requires a number".to_owned())?;
                timeout_ms = raw
                    .parse::<u64>()
                    .map_err(|e| format!("invalid --timeout-ms '{raw}': {e}"))?;
            }
            "--only" => {
                let raw = args.next().ok_or_else(|| {
                    "--only requires a comma-separated list of case IDs".to_owned()
                })?;
                only_ids = Some(
                    raw.split(',')
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty())
                        .collect(),
                );
            }
            "--report-out" => {
                let raw = args
                    .next()
                    .ok_or_else(|| "--report-out requires a file path".to_owned())?;
                report_out = Some(PathBuf::from(raw));
            }
            "--set-keyring" => set_keyring = true,
            "--check-keyring" => check_keyring = true,
            "--list-models" => list_models = true,
            "--help" | "-h" => {
                print_usage();
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    let models: Vec<String> = models_raw
        .split(',')
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();

    if models.is_empty() && !set_keyring && !check_keyring && !list_models {
        return Err("at least one model must be provided via --models".to_owned());
    }

    Ok(CliArgs {
        base_url,
        provider_name,
        models,
        delay_ms,
        timeout_ms,
        only_ids,
        report_out,
        set_keyring,
        check_keyring,
        list_models,
    })
}

fn print_usage() {
    println!(
        "QuickWrite Phase 3 Benchmark Runner\n\
         \n\
         Usage:\n\
           cargo run -p quickwrite-core --example benchmark -- [OPTIONS]\n\
         \n\
         Options:\n\
           --models <m1,m2,...>    Comma-separated model IDs (default: {DEFAULT_MODELS})\n\
           --base-url <url>        OpenAI-compatible base URL (default: {DEFAULT_PROVIDER_BASE_URL})\n\
           --name <name>           Provider label (default: Groq)\n\
           --delay-ms <ms>         Pause between requests to respect rate limits (default: 3000)\n\
           --timeout-ms <ms>       Per-request timeout in ms (default: {DEFAULT_TIMEOUT_MS})\n\
           --only <id1,id2>        Run only specific benchmark case IDs\n\
           --report-out <path>     Write Markdown report with metrics and outputs\n\
           --set-keyring           Store API key into GNOME Keyring (from QUICKWRITE_API_KEY/GROQ_API_KEY or stdin)\n\
           --check-keyring         Check whether provider_api_key is present in GNOME Keyring\n\
           --list-models           List active models from GET <base_url>/models"
    );
}

fn read_env_api_key() -> Option<String> {
    env::var("QUICKWRITE_API_KEY")
        .ok()
        .or_else(|| env::var("GROQ_API_KEY").ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn percentile_ms(sorted: &[u64], pct: f64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let idx = ((sorted.len() as f64) * pct).ceil() as usize;
    let clamped = idx.saturating_sub(1).min(sorted.len() - 1);
    sorted[clamped]
}

struct CaseRunOutcome {
    case_id: String,
    operation: Operation,
    expected_lang: String,
    latency_ms: u64,
    passed_pipeline: bool,
    preamble_hit: Option<&'static str>,
    error_kind: Option<String>,
    error_message: Option<String>,
    output_text: Option<String>,
}

struct ModelSummary {
    model: String,
    outcomes: Vec<CaseRunOutcome>,
}

impl ModelSummary {
    fn latencies_sorted(&self) -> Vec<u64> {
        let mut vals: Vec<u64> = self
            .outcomes
            .iter()
            .filter(|o| o.passed_pipeline)
            .map(|o| o.latency_ms)
            .collect();
        vals.sort_unstable();
        vals
    }

    fn passed_count(&self) -> usize {
        self.outcomes.iter().filter(|o| o.passed_pipeline).count()
    }

    fn preamble_count(&self) -> usize {
        self.outcomes
            .iter()
            .filter(|o| o.preamble_hit.is_some())
            .count()
    }
}

fn render_markdown_report(
    base_url: &str,
    provider_name: &str,
    cases: &[BenchmarkCase],
    summaries: &[ModelSummary],
) -> String {
    let mut md = String::new();
    md.push_str("# Benchmark Real — Fase 3 (QuickWrite API-only)\n\n");
    md.push_str(&format!(
        "- **Provedor:** {provider_name} (`{base_url}`)\n\
         - **Casos executados:** {} (5+ por operação)\n\
         - **Meta de latência:** mediana ≤ 3.000 ms, p95 ≤ 5.000 ms\n\
         - **Meta de integridade:** 100% preservação de `` ``` `` / URLs / `` `inline code` `` e 0% preâmbulos\n\n",
        cases.len()
    ));

    md.push_str("## Resumo quantitativo\n\n");
    md.push_str("| Modelo | Passaram | Preservação | Preâmbulos | Min (ms) | Mediana p50 (ms) | p95 (ms) | Max (ms) |\n");
    md.push_str("|---|---:|---:|---:|---:|---:|---:|---:|\n");

    for summary in summaries {
        let total = summary.outcomes.len();
        let passed = summary.passed_count();
        let preambles = summary.preamble_count();
        let lat = summary.latencies_sorted();
        let min = lat.first().copied().unwrap_or(0);
        let p50 = percentile_ms(&lat, 0.50);
        let p95 = percentile_ms(&lat, 0.95);
        let max = lat.last().copied().unwrap_or(0);
        let pass_pct = if total > 0 {
            (passed as f64 / total as f64) * 100.0
        } else {
            0.0
        };
        let preamble_pct = if passed > 0 {
            (preambles as f64 / passed as f64) * 100.0
        } else {
            0.0
        };
        md.push_str(&format!(
            "| `{}` | {}/{} | {:.1}% | {} ({:.1}%) | {} | {} | {} | {} |\n",
            summary.model, passed, total, pass_pct, preambles, preamble_pct, min, p50, p95, max
        ));
    }

    md.push_str("\n## Saídas detalhadas por modelo (revisão qualitativa)\n\n");
    for summary in summaries {
        md.push_str(&format!("### Modelo: `{}`\n\n", summary.model));
        for outcome in &summary.outcomes {
            let status = if outcome.passed_pipeline && outcome.preamble_hit.is_none() {
                "OK"
            } else if outcome.passed_pipeline {
                "PREAMBLE"
            } else {
                "FAIL"
            };
            md.push_str(&format!(
                "#### `{}` (`{}`, lang=`{}`) — **{}** ({} ms)\n\n",
                outcome.case_id,
                outcome.operation.as_id(),
                outcome.expected_lang,
                status,
                outcome.latency_ms
            ));
            if let Some(hit) = outcome.preamble_hit {
                md.push_str(&format!("- Preâmbulo detectado: `{hit}`\n\n"));
            }
            if let Some(ref err_kind) = outcome.error_kind {
                md.push_str(&format!(
                    "- Erro (`{err_kind}`): {}\n\n",
                    outcome.error_message.as_deref().unwrap_or("")
                ));
            }
            if let Some(ref text) = outcome.output_text {
                md.push_str("~~~~text\n");
                md.push_str(text);
                if !text.ends_with('\n') {
                    md.push('\n');
                }
                md.push_str("~~~~\n\n");
            }
        }
    }

    md
}

#[tokio::main]
async fn main() {
    let args = match parse_args() {
        Ok(a) => a,
        Err(err) => {
            eprintln!("error: {err}");
            std::process::exit(2);
        }
    };

    if args.check_keyring {
        let store = Oo7SecretStore::new();
        match store.get_secret(PROVIDER_API_KEY_NAME).await {
            Ok(Some(val)) if !val.trim().is_empty() => {
                println!(
                    "GNOME Keyring: provider_api_key PRESENT (len={})",
                    val.trim().len()
                );
            }
            Ok(_) => {
                println!("GNOME Keyring: provider_api_key MISSING");
                std::process::exit(1);
            }
            Err(err) => {
                eprintln!("GNOME Keyring error: {err}");
                std::process::exit(1);
            }
        }
        return;
    }

    if args.set_keyring {
        let key = match read_env_api_key() {
            Some(k) => k,
            None => {
                eprint!("Cole a chave de API (nao sera ecoada nos logs) e pressione Enter: ");
                let mut line = String::new();
                if let Err(err) = io::stdin().lock().read_line(&mut line) {
                    eprintln!("Falha ao ler stdin: {err}");
                    std::process::exit(1);
                }
                line.trim().to_owned()
            }
        };
        if key.is_empty() {
            eprintln!("Chave vazia; nada foi gravado.");
            std::process::exit(2);
        }
        let store = Oo7SecretStore::new();
        match store.set_secret(PROVIDER_API_KEY_NAME, &key).await {
            Ok(()) => {
                println!(
                    "Chave salva com sucesso no GNOME Keyring em '{PROVIDER_API_KEY_NAME}' (len={}).",
                    key.len()
                );
            }
            Err(err) => {
                eprintln!("Falha ao salvar no GNOME Keyring: {err}");
                std::process::exit(1);
            }
        }
        return;
    }

    let secret_store: Arc<dyn SecretStore> = if let Some(env_key) = read_env_api_key() {
        println!("[auth] Usando chave efemera de variavel de ambiente (nao persistida).");
        Arc::new(EphemeralKeyStore { api_key: env_key })
    } else {
        let store = Arc::new(Oo7SecretStore::new());
        match store.get_secret(PROVIDER_API_KEY_NAME).await {
            Ok(Some(k)) if !k.trim().is_empty() => {
                println!(
                    "[auth] Usando chave armazenada no GNOME Keyring ('{PROVIDER_API_KEY_NAME}')."
                );
                store
            }
            Ok(_) => {
                eprintln!(
                    "Nenhuma chave de API encontrada.\n\
                     Salve sua chave da Groq no GNOME Keyring com:\n  \
                     QUICKWRITE_API_KEY='gsk_...' cargo run -p quickwrite-core --example benchmark -- --set-keyring\n\
                     Ou passe QUICKWRITE_API_KEY='gsk_...' diretamente ao executar o benchmark."
                );
                std::process::exit(1);
            }
            Err(err) => {
                eprintln!("Erro ao consultar GNOME Keyring: {err}");
                std::process::exit(1);
            }
        }
    };

    if args.list_models {
        let key = secret_store
            .get_secret(PROVIDER_API_KEY_NAME)
            .await
            .expect("keyring read failed")
            .expect("missing api key");
        let url = format!("{}/models", args.base_url.trim_end_matches('/'));
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("client init");
        let resp = client
            .get(&url)
            .bearer_auth(key.trim())
            .send()
            .await
            .expect("GET /models failed");
        println!("GET {url} -> HTTP {}", resp.status());
        let json: serde_json::Value = resp.json().await.expect("invalid JSON from /models");
        if let Some(arr) = json.get("data").and_then(|v| v.as_array()) {
            let mut ids: Vec<&str> = arr
                .iter()
                .filter_map(|item| item.get("id").and_then(|v| v.as_str()))
                .collect();
            ids.sort_unstable();
            for id in ids {
                println!("  - {id}");
            }
        } else {
            println!("Unexpected /models shape");
        }
        return;
    }

    let all_cases: Vec<BenchmarkCase> =
        serde_json::from_str(EMBEDDED_CASES_JSON).expect("embedded cases.json must be valid JSON");

    let cases: Vec<BenchmarkCase> = match &args.only_ids {
        Some(filter) => all_cases
            .into_iter()
            .filter(|c| filter.iter().any(|id| id == &c.id))
            .collect(),
        None => all_cases,
    };

    if cases.is_empty() {
        eprintln!("Nenhum caso selecionado para benchmark.");
        std::process::exit(2);
    }

    println!(
        "Executando {} casos em {} modelo(s) contra {} ({}) com delay={} ms...",
        cases.len(),
        args.models.len(),
        args.provider_name,
        args.base_url,
        args.delay_ms
    );

    let mut summaries = Vec::new();
    let mut is_first_request = true;

    for model in &args.models {
        println!("\n=== Modelo: {model} ===");
        let cfg = ProviderConfig {
            kind: ProviderKind::OpenAiCompat,
            name: args.provider_name.clone(),
            base_url: args.base_url.clone(),
            model: model.clone(),
            privacy_acknowledged: true,
        };
        let provider = match OpenAiCompatProvider::new(cfg, Arc::clone(&secret_store)) {
            Ok(p) => p,
            Err(err) => {
                eprintln!("Falha ao construir provedor para '{model}': {err}");
                std::process::exit(1);
            }
        };

        let mut outcomes = Vec::with_capacity(cases.len());
        for case in &cases {
            if !is_first_request && args.delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(args.delay_ms)).await;
            }
            is_first_request = false;

            let res = run_transform_pipeline(
                &provider,
                case.operation,
                &case.input,
                DEFAULT_MAX_CHARS,
                args.timeout_ms,
                CancellationToken::new(),
            )
            .await;

            match res {
                Ok(ok) => {
                    let preamble_hit = detect_conversational_preamble(&ok.output_text);
                    let tag = if preamble_hit.is_some() {
                        "PREAMBLE"
                    } else {
                        "OK"
                    };
                    println!(
                        "  [{}] {:5} {:15} {:>5} ms  (in={} -> out={} chars) — {}",
                        tag,
                        case.id,
                        case.operation.as_id(),
                        ok.latency_ms,
                        ok.input_chars,
                        ok.output_chars,
                        case.description
                    );
                    outcomes.push(CaseRunOutcome {
                        case_id: case.id.clone(),
                        operation: case.operation,
                        expected_lang: case.expected_lang.clone(),
                        latency_ms: ok.latency_ms,
                        passed_pipeline: true,
                        preamble_hit,
                        error_kind: None,
                        error_message: None,
                        output_text: Some(ok.output_text),
                    });
                }
                Err(err) => {
                    println!(
                        "  [FAIL] {:5} {:15} err={} ({})",
                        case.id,
                        case.operation.as_id(),
                        err.error_kind(),
                        err
                    );
                    outcomes.push(CaseRunOutcome {
                        case_id: case.id.clone(),
                        operation: case.operation,
                        expected_lang: case.expected_lang.clone(),
                        latency_ms: 0,
                        passed_pipeline: false,
                        preamble_hit: None,
                        error_kind: Some(err.error_kind().to_owned()),
                        error_message: Some(err.to_string()),
                        output_text: None,
                    });
                }
            }
        }

        let summary = ModelSummary {
            model: model.clone(),
            outcomes,
        };
        let lat = summary.latencies_sorted();
        println!(
            "Resumo {}: {}/{} OK | preambulos={} | p50={} ms | p95={} ms | max={} ms",
            summary.model,
            summary.passed_count(),
            summary.outcomes.len(),
            summary.preamble_count(),
            percentile_ms(&lat, 0.50),
            percentile_ms(&lat, 0.95),
            lat.last().copied().unwrap_or(0),
        );
        summaries.push(summary);
    }

    if let Some(report_path) = &args.report_out {
        let md = render_markdown_report(&args.base_url, &args.provider_name, &cases, &summaries);
        if let Some(parent) = report_path.parent()
            && !parent.as_os_str().is_empty()
        {
            let _ = fs::create_dir_all(parent);
        }
        fs::write(report_path, md).expect("failed to write benchmark report");
        println!("\nRelatorio salvo em: {}", report_path.display());
    }
}
