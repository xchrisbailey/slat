#![forbid(unsafe_code)]
//! Rust side of the Rust vs Blood benchmarks. Workloads and JSON schema mirror `pkg/slat_bench` in
//! `xchrisbailey/slat-blood`, which also holds the harness, filter corpus and reports.

mod tier2;
mod tier3;
mod tier4;

use serde::Serialize;
use serde_json::Value;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Debug, Clone, Serialize)]
pub struct BenchEntry {
    pub name: String,
    pub unit: String,
    pub iterations: usize,
    pub ops_per_iter: u64,
    pub samples: Vec<f64>,
    pub median: f64,
    pub p95: f64,
    pub p99: f64,
    pub mean: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra: Option<Value>,
}

impl BenchEntry {
    pub fn from_samples(
        name: impl Into<String>,
        unit: impl Into<String>,
        ops_per_iter: u64,
        samples: Vec<f64>,
        extra: Option<Value>,
    ) -> Self {
        let mut sorted = samples.clone();
        sorted.sort_by(f64::total_cmp);
        let median = percentile(&sorted, 0.50);
        let p95 = percentile(&sorted, 0.95);
        let p99 = percentile(&sorted, 0.99);
        let mean = if samples.is_empty() {
            0.0
        } else {
            samples.iter().sum::<f64>() / (samples.len() as f64)
        };
        Self {
            name: name.into(),
            unit: unit.into(),
            iterations: samples.len(),
            ops_per_iter,
            samples,
            median,
            p95,
            p99,
            mean,
            extra,
        }
    }
}

pub fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    if sorted.len() == 1 {
        return sorted[0];
    }
    let idx = p.clamp(0.0, 1.0) * ((sorted.len() - 1) as f64);
    let lo = idx.floor() as usize;
    let hi = idx.ceil() as usize;
    let frac = idx - (lo as f64);
    sorted[lo] + (sorted[hi] - sorted[lo]) * frac
}

#[derive(Debug, Serialize)]
struct BenchOutput {
    impl_name: String,
    tier: String,
    benchmarks: Vec<BenchEntry>,
}

fn print_usage() {
    eprintln!(
        "usage:\n  slat-bench --tier2 --corpus <path>\n  slat-bench --tier3\n  slat-bench --tier4 --engine <path> --base-url <url> --filter-dir <dir>"
    );
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        print_usage();
        return ExitCode::from(2);
    }

    let mut mode = String::new();
    let mut corpus_path = PathBuf::new();
    let mut engine_bin = PathBuf::new();
    let mut base_url = String::new();
    let mut filter_dir = PathBuf::new();
    let mut label = String::from("rust");

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--tier2" => mode = "tier2".to_string(),
            "--tier3" => mode = "tier3".to_string(),
            "--tier4" => mode = "tier4".to_string(),
            "--corpus" => {
                i += 1;
                if i < args.len() {
                    corpus_path = PathBuf::from(&args[i]);
                }
            }
            "--engine" => {
                i += 1;
                if i < args.len() {
                    engine_bin = PathBuf::from(&args[i]);
                }
            }
            "--base-url" => {
                i += 1;
                if i < args.len() {
                    base_url = args[i].clone();
                }
            }
            "--filter-dir" => {
                i += 1;
                if i < args.len() {
                    filter_dir = PathBuf::from(&args[i]);
                }
            }
            "--label" => {
                i += 1;
                if i < args.len() {
                    label = args[i].clone();
                }
            }
            other => {
                eprintln!("unknown argument: {other}");
                print_usage();
                return ExitCode::from(2);
            }
        }
        i += 1;
    }

    let result = match mode.as_str() {
        "tier2" => {
            if corpus_path.as_os_str().is_empty() {
                eprintln!("--tier2 requires --corpus");
                return ExitCode::from(2);
            }
            tier2::run(&corpus_path)
        }
        "tier3" => tier3::run(),
        "tier4" => {
            if engine_bin.as_os_str().is_empty() || base_url.is_empty() {
                eprintln!("--tier4 requires --engine and --base-url");
                return ExitCode::from(2);
            }
            tier4::run(&engine_bin, &base_url, &filter_dir)
        }
        _ => {
            print_usage();
            return ExitCode::from(2);
        }
    };

    match result {
        Ok(benchmarks) => {
            let out = BenchOutput {
                impl_name: label,
                tier: mode,
                benchmarks,
            };
            match serde_json::to_string_pretty(&out) {
                Ok(json) => {
                    println!("{json}");
                    ExitCode::SUCCESS
                }
                Err(err) => {
                    eprintln!("json serialize error: {err}");
                    ExitCode::FAILURE
                }
            }
        }
        Err(err) => {
            eprintln!("benchmark error: {err}");
            ExitCode::FAILURE
        }
    }
}
