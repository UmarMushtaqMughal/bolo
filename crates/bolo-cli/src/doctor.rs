//! `bolo-cli doctor`: what works on this computer and what does not.

use anyhow::Result;
use bolo_audio::capture;
use bolo_core::catalog::{self, Component};
use bolo_core::config::LlmProvider;
use bolo_core::hardware;
use bolo_core::llm::{Endpoint, LlmClient};
use bolo_core::net::Reach;
use bolo_core::{Config, Paths};
use bolo_platform::{Desktop, PermissionState};
use bolo_runtime::speech::choose_model;
use bolo_runtime::Launcher;

struct Report {
    problems: usize,
}

impl Report {
    fn line(&mut self, good: bool, name: &str, detail: impl std::fmt::Display) {
        self.problems += usize::from(!good);
        println!("  {} {name:<24} {detail}", if good { "ok " } else { "!! " });
    }
}

fn gigabytes(bytes: u64) -> f64 {
    bytes as f64 / (1u64 << 30) as f64
}

pub fn run(paths: &Paths) -> Result<()> {
    let launcher = Launcher::this_program()?;
    let hardware = crate::detect(paths, &launcher);
    let loaded = Config::load(&paths.config());
    let config = loaded.config;
    let mut report = Report { problems: 0 };

    println!("Computer");
    report.line(
        true,
        "System",
        format!("{} ({})", hardware.os, hardware.architecture),
    );
    report.line(
        true,
        "Processor",
        format!("{}, {} cores", hardware.cpu, hardware.physical_cores),
    );
    report.line(
        hardware.memory_available > 2 << 30,
        "Memory",
        format!(
            "{:.1} of {:.1} GB free",
            gigabytes(hardware.memory_available),
            gigabytes(hardware.memory_total)
        ),
    );
    for gpu in &hardware.gpus {
        report.line(
            true,
            "Graphics",
            format!(
                "{} · {}, {:.1} of {:.1} GB free{}",
                gpu.description,
                gpu.kind,
                gigabytes(gpu.memory_free),
                gigabytes(gpu.memory_total),
                if gpu.is_integrated {
                    " (shared, not used)"
                } else {
                    ""
                }
            ),
        );
    }
    report.line(
        hardware.disk_free > 1 << 30,
        "Disk",
        format!(
            "{:.1} GB free for {}",
            gigabytes(hardware.disk_free),
            paths.root().display()
        ),
    );
    let recommended = hardware.recommend();
    report.line(
        true,
        "Suggested models",
        format!("{} and {}", recommended.speech_model, recommended.language_model),
    );

    println!("\nPermissions");
    for permission in bolo_platform::desktop().permissions() {
        report.line(
            permission.state != PermissionState::Denied,
            permission.name,
            permission.explanation,
        );
    }
    match capture::microphones() {
        Ok(microphones) if microphones.is_empty() => {
            report.line(false, "Microphones", "none found");
        }
        Ok(microphones) => {
            for microphone in microphones {
                let mark = if microphone.is_default { " (default)" } else { "" };
                report.line(true, "Microphone", format!("{}{mark}", microphone.name));
            }
        }
        Err(error) => report.line(false, "Microphones", error),
    }

    println!("\nSpeech");
    if let Some(problem) = &loaded.problem {
        report.line(false, "Settings", problem);
    }
    match catalog::engine(Component::Speech) {
        Some(engine) => {
            let installed = engine.installed(paths).is_some();
            report.line(
                installed,
                "Engine",
                if installed {
                    format!("transcribe.cpp {}", engine.version)
                } else {
                    "not installed. Run: bolo-cli setup".into()
                },
            );
        }
        None => report.line(false, "Engine", "no build for this system yet"),
    }
    match choose_model(&config.speech, paths, &hardware) {
        Ok(model) => {
            report.line(true, "Model", &model.name);
            if let Some(spec) = model.spec {
                let warning = hardware::memory_warning(spec, hardware.memory_available);
                report.line(
                    warning.is_none(),
                    "Room for it",
                    warning.unwrap_or_else(|| format!("needs about {} MB", spec.memory_mb)),
                );
            }
        }
        Err(problem) => report.line(false, "Model", problem),
    }

    println!("\nRewriting");
    match config.llm.provider {
        LlmProvider::Off => report.line(true, "Off", "every mode inserts your exact words"),
        LlmProvider::BuiltIn => {
            let engine = catalog::engine(Component::LanguageServer);
            let installed = engine.is_some_and(|engine| engine.installed(paths).is_some());
            report.line(
                installed,
                "Engine",
                engine.map_or_else(
                    || "no build for this system yet".into(),
                    |engine| format!("llama.cpp {}", engine.version),
                ),
            );
            match bolo_runtime::language::choose_model(&config.llm, paths, &hardware) {
                Ok(spec) => {
                    let warning = hardware::memory_warning(spec, hardware.memory_available);
                    report.line(
                        warning.is_none(),
                        "Model",
                        warning.unwrap_or_else(|| spec.name.into()),
                    );
                }
                Err(problem) => report.line(false, "Model", problem),
            }
        }
        LlmProvider::Ollama | LlmProvider::LlamaCpp => {
            let endpoint = if config.llm.provider == LlmProvider::Ollama {
                Endpoint::Ollama {
                    url: config.llm.ollama_url.clone(),
                    model: config.llm.ollama_model.clone(),
                }
            } else {
                Endpoint::LlamaCpp {
                    url: config.llm.llama_cpp_url.clone(),
                    api_key: None,
                }
            };
            let reach = if config.network.allow_lan {
                Reach::LocalNetwork
            } else {
                Reach::Loopback
            };
            match LlmClient::new(endpoint, reach).health() {
                Ok(health) => report.line(true, "Server", health.models.join(", ")),
                Err(problem) => report.line(false, "Server", problem),
            }
        }
    }

    println!("\nPrivacy");
    report.line(
        true,
        "Network",
        if config.network.allow_lan {
            "this computer and your local network; the internet is blocked"
        } else {
            "this computer only"
        },
    );
    if report.problems == 0 {
        println!("\nEverything is ready.");
        Ok(())
    } else {
        anyhow::bail!("{} thing(s) need attention, marked with !!", report.problems)
    }
}
