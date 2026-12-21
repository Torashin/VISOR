//! Spoken speaker commands, recognised offline by Windows.
//!
//! The recognizer only listens for the phrases below, so speech stays on the
//! PC and needs no download. "Muso" is not a dictionary word, so each command
//! is also listed with the spellings Windows is likely to hear it as.

use std::sync::mpsc;
use std::time::Duration;
use windows::Foundation::Collections::IIterable;
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::SpeechRecognition::{
    SpeechContinuousRecognitionCompletedEventArgs,
    SpeechContinuousRecognitionResultGeneratedEventArgs, SpeechContinuousRecognitionSession,
    SpeechRecognitionConfidence, SpeechRecognitionListConstraint, SpeechRecognitionResultStatus,
    SpeechRecognizer,
};
use windows::core::HSTRING;

const SPEAKER_NAMES: [&str; 3] = ["Muso", "Mu so", "Moo so"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heard {
    Connect,
    Disconnect,
}

/// Every phrase the recognizer listens for.
pub fn phrases() -> Vec<String> {
    ["connect", "disconnect"]
        .iter()
        .flat_map(|verb| {
            SPEAKER_NAMES
                .iter()
                .map(move |name| format!("{verb} {name}"))
        })
        .collect()
}

/// The command a recognised phrase stands for.
pub fn command(text: &str) -> Option<Heard> {
    let first = text.split_whitespace().next()?.to_ascii_lowercase();
    match first.as_str() {
        "connect" => Some(Heard::Connect),
        "disconnect" => Some(Heard::Disconnect),
        _ => None,
    }
}

/// Low-confidence matches are mostly music or talk that happens to sound
/// like a phrase, so only High and Medium act.
pub fn accepted(confidence: SpeechRecognitionConfidence) -> bool {
    confidence == SpeechRecognitionConfidence::High
        || confidence == SpeechRecognitionConfidence::Medium
}

/// Waits after a failed start: 30 s, doubling to at most 10 min, so a missing
/// microphone costs nothing noticeable.
fn backoff(failures: u32) -> Duration {
    Duration::from_secs(30u64.saturating_mul(1 << failures.min(5)).min(600))
}

/// Listen on a thread of its own for as long as VISOR runs.
pub fn spawn(on_heard: impl Fn(Heard) + Send + Sync + 'static) -> std::io::Result<()> {
    let on_heard = std::sync::Arc::new(on_heard);
    std::thread::Builder::new()
        .name("voice".into())
        .spawn(move || {
            // SAFETY: initialises COM for this thread, which owns every
            // recognizer object it creates.
            let com = unsafe {
                windows::Win32::System::Com::CoInitializeEx(
                    None,
                    windows::Win32::System::Com::COINIT_MULTITHREADED,
                )
            };
            if com.is_err() {
                tracing::warn!(hr = ?com, "voice: COM unavailable; no spoken commands this run");
                return;
            }
            let mut failures = 0;
            loop {
                match listen(std::sync::Arc::clone(&on_heard)) {
                    Ok(status) => {
                        failures = 0;
                        tracing::info!(?status, "voice: listening stopped; restarting");
                        std::thread::sleep(Duration::from_secs(2));
                    }
                    Err(error) => {
                        let wait = backoff(failures);
                        failures += 1;
                        tracing::warn!(%error, ?wait, "voice: could not listen");
                        std::thread::sleep(wait);
                    }
                }
            }
        })
        .map(|_| ())
}

/// One recognition session, from start until Windows ends it.
fn listen(
    on_heard: std::sync::Arc<impl Fn(Heard) + Send + Sync + 'static>,
) -> windows::core::Result<SpeechRecognitionResultStatus> {
    let recognizer = SpeechRecognizer::new()?;
    let list: Vec<HSTRING> = phrases().iter().map(HSTRING::from).collect();
    let constraint = SpeechRecognitionListConstraint::Create(&IIterable::try_from(list)?)?;
    recognizer.Constraints()?.Append(&constraint)?;
    let compiled = recognizer.CompileConstraintsAsync()?.get()?;
    if compiled.Status()? != SpeechRecognitionResultStatus::Success {
        return Err(windows::core::Error::new(
            windows::Win32::Foundation::E_FAIL,
            format!("phrases did not compile: {:?}", compiled.Status()?),
        ));
    }

    let session = recognizer.ContinuousRecognitionSession()?;
    // The default stops listening after a short silence.
    let _ = session.SetAutoStopSilenceTimeout(TimeSpan::from(Duration::from_secs(24 * 3600)));
    session.ResultGenerated(&TypedEventHandler::<
        SpeechContinuousRecognitionSession,
        SpeechContinuousRecognitionResultGeneratedEventArgs,
    >::new(move |_, args| {
        let Some(args) = args.as_ref() else {
            return Ok(());
        };
        let result = args.Result()?;
        let text = result.Text()?.to_string();
        let confidence = result.Confidence()?;
        let act =
            accepted(confidence) && result.Status()? == SpeechRecognitionResultStatus::Success;
        let raw = result.RawConfidence().unwrap_or(0.0);
        // Background sound arrives as a rejected result with no text, every
        // few seconds while anything plays.
        if text.is_empty() {
            tracing::trace!(?confidence, raw, "voice: rejected sound");
        } else {
            tracing::info!(%text, ?confidence, raw, act, "voice: heard");
        }
        if act && let Some(heard) = command(&text) {
            on_heard(heard);
        }
        Ok(())
    }))?;
    let (done_tx, done_rx) = mpsc::channel();
    session.Completed(&TypedEventHandler::<
        SpeechContinuousRecognitionSession,
        SpeechContinuousRecognitionCompletedEventArgs,
    >::new(move |_, args| {
        let status = args
            .as_ref()
            .and_then(|a| a.Status().ok())
            .unwrap_or(SpeechRecognitionResultStatus::Unknown);
        let _ = done_tx.send(status);
        Ok(())
    }))?;
    session.StartAsync()?.get()?;
    tracing::info!(phrases = ?phrases(), "voice: listening");
    // The recognizer must stay alive while the session runs.
    let status = done_rx
        .recv()
        .unwrap_or(SpeechRecognitionResultStatus::Unknown);
    drop(recognizer);
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_phrase_maps_to_its_command() {
        for phrase in phrases() {
            let expected = if phrase.starts_with("dis") {
                Heard::Disconnect
            } else {
                Heard::Connect
            };
            assert_eq!(command(&phrase), Some(expected), "{phrase}");
        }
        assert_eq!(command("Connect Muso."), Some(Heard::Connect));
        assert_eq!(command("play music"), None);
        assert_eq!(command(""), None);
    }

    #[test]
    fn only_high_and_medium_confidence_act() {
        assert!(accepted(SpeechRecognitionConfidence::High));
        assert!(accepted(SpeechRecognitionConfidence::Medium));
        assert!(!accepted(SpeechRecognitionConfidence::Low));
        assert!(!accepted(SpeechRecognitionConfidence::Rejected));
    }

    #[test]
    fn retries_back_off_to_ten_minutes() {
        assert_eq!(backoff(0), Duration::from_secs(30));
        assert_eq!(backoff(1), Duration::from_secs(60));
        assert_eq!(backoff(20), Duration::from_secs(600));
    }
}
