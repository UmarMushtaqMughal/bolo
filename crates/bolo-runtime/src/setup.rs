//! Installs engines and models, for the command line and the Models page.

use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use bolo_core::catalog::{self, Component, EngineSpec, ModelSpec};
use bolo_core::download::{self, DownloadError};
use bolo_core::Paths;
use serde::Serialize;

#[derive(Clone, Copy)]
pub enum Item {
    Engine(&'static EngineSpec),
    Model(&'static ModelSpec),
}

impl Item {
    pub fn id(&self) -> &'static str {
        match self {
            Self::Engine(engine) => match engine.component {
                Component::Speech => "speech-engine",
                Component::LanguageServer => "language-engine",
            },
            Self::Model(model) => model.id,
        }
    }

    pub fn name(&self) -> String {
        match self {
            Self::Engine(engine) => match engine.component {
                Component::Speech => format!("Speech engine (transcribe.cpp {})", engine.version),
                Component::LanguageServer => format!("Language engine (llama.cpp {})", engine.version),
            },
            Self::Model(model) => model.name.into(),
        }
    }

    pub fn bytes(&self) -> u64 {
        match self {
            Self::Engine(engine) => engine.bytes,
            Self::Model(model) => model.bytes,
        }
    }

    pub fn is_installed(&self, paths: &Paths) -> bool {
        match self {
            Self::Engine(engine) => engine.installed(paths).is_some(),
            Self::Model(model) => model.is_installed(paths),
        }
    }

    pub fn find(id: &str) -> Option<Self> {
        match id {
            "speech-engine" => catalog::engine(Component::Speech).map(Self::Engine),
            "language-engine" => catalog::engine(Component::LanguageServer).map(Self::Engine),
            _ => catalog::find(id).map(Self::Model),
        }
    }
}

/// Everything a speech model and an optional language model need to run.
pub fn plan(speech: Option<&str>, language: Option<&str>) -> Result<Vec<Item>, DownloadError> {
    let mut ids = Vec::new();
    if let Some(speech) = speech {
        ids.extend(["speech-engine", catalog::VOICE_DETECTION, speech]);
    }
    if let Some(language) = language {
        ids.extend(["language-engine", language]);
    }
    ids.into_iter()
        .map(|id| Item::find(id).ok_or(DownloadError::UnsupportedPlatform))
        .collect()
}

/// What else must be installed for `item` to be of use.
pub fn with_requirements(item: Item) -> Result<Vec<Item>, DownloadError> {
    match item {
        Item::Model(model) => match model.role {
            catalog::Role::Speech => plan(Some(model.id), None),
            catalog::Role::Language => plan(None, Some(model.id)),
            _ => Ok(vec![item]),
        },
        Item::Engine(_) => Ok(vec![item]),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct InstallProgress {
    pub id: &'static str,
    pub name: String,
    pub received: u64,
    pub total: u64,
    pub bytes_per_second: u64,
}

pub fn install(
    items: &[Item],
    paths: &Paths,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(InstallProgress),
) -> Result<(), DownloadError> {
    for item in items.iter().filter(|item| !item.is_installed(paths)) {
        let started = Instant::now();
        let mut first = None;
        let mut last_report = started.checked_sub(Duration::from_secs(1)).unwrap_or(started);
        let mut report = |progress: download::Progress| {
            let begin = *first.get_or_insert(progress.received);
            if last_report.elapsed() < Duration::from_millis(200) && progress.received < progress.total {
                return;
            }
            last_report = Instant::now();
            let seconds = started.elapsed().as_secs_f64().max(0.25);
            on_progress(InstallProgress {
                id: item.id(),
                name: item.name(),
                received: progress.received,
                total: progress.total,
                bytes_per_second: ((progress.received - begin.min(progress.received)) as f64 / seconds)
                    as u64,
            });
        };
        match item {
            Item::Engine(engine) => {
                download::engine(engine, paths, cancel, &mut report)?;
            }
            Item::Model(model) => {
                download::model(model, paths, cancel, &mut report)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_speech_model_brings_what_it_needs() {
        if catalog::engine(Component::Speech).is_none() {
            return; // No engine build for this platform.
        }
        let items = with_requirements(Item::find(catalog::SPEECH_DEFAULT).unwrap()).unwrap();
        let ids: Vec<&str> = items.iter().map(Item::id).collect();
        assert_eq!(
            ids,
            ["speech-engine", catalog::VOICE_DETECTION, catalog::SPEECH_DEFAULT]
        );
        assert!(plan(Some("no-such-model"), None).is_err());
    }
}
