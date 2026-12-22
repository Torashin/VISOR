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
    SpeechRecognizer, SpeechRecognizerStateChangedEventArgs,
};
use windows::core::HSTRING;

const SPEAKER_NAMES: [&str; 3] = ["Muso", "Mu so", "Moo so"];
/// A session can go deaf without ending: on 21 Dec 2026 one heard nothing for
/// 30 hours after working, with no Completed event, while a new one heard at
/// once. Starting a fresh session this often bounds how long that lasts.
const REFRESH: Duration = Duration::from_secs(600);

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

/// The lowest raw score a Low-confidence match needs to act. On 21 Dec 2026,
/// at the desk on the Umik-1, "connect Muso" scored 0.13 to 0.27, always Low,
/// while 20 s of ordinary talk with near words ("connect", "museum",
/// "disconnected") only ever came back Rejected at 0.0.
const LOW_FLOOR: f64 = 0.1;

pub fn accepted(confidence: SpeechRecognitionConfidence, raw: f64) -> bool {
    confidence == SpeechRecognitionConfidence::High
        || confidence == SpeechRecognitionConfidence::Medium
        || (confidence == SpeechRecognitionConfidence::Low && raw >= LOW_FLOOR)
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
            tracing::info!(phrases = ?phrases(), "voice: listening");
            let mut failures = 0;
            loop {
                match listen(std::sync::Arc::clone(&on_heard), REFRESH) {
                    Ok(None) => failures = 0,
                    Ok(Some(status)) => {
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

/// One recognition session, until Windows ends it (its status) or `refresh`
/// passes (None).
fn listen(
    on_heard: std::sync::Arc<impl Fn(Heard) + Send + Sync + 'static>,
    refresh: Duration,
) -> windows::core::Result<Option<SpeechRecognitionResultStatus>> {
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

    recognizer.StateChanged(&TypedEventHandler::<
        SpeechRecognizer,
        SpeechRecognizerStateChangedEventArgs,
    >::new(|_, args| {
        if let Some(args) = args.as_ref() {
            tracing::trace!(state = ?args.State()?, "voice: recognizer state");
        }
        Ok(())
    }))?;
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
        let raw = result.RawConfidence().unwrap_or(0.0);
        let act =
            accepted(confidence, raw) && result.Status()? == SpeechRecognitionResultStatus::Success;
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
    tracing::debug!("voice: session started");
    // The recognizer must stay alive while the session runs.
    let ended = match done_rx.recv_timeout(refresh) {
        Ok(status) => Some(status),
        Err(mpsc::RecvTimeoutError::Timeout) => {
            session.CancelAsync()?.get()?;
            let _ = done_rx.recv_timeout(Duration::from_secs(5));
            None
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => Some(SpeechRecognitionResultStatus::Unknown),
    };
    drop(recognizer);
    Ok(ended)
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
    #[ignore = "opens the default microphone"]
    fn a_session_is_replaced_after_the_refresh_time() {
        // SAFETY: COM for this test thread, which owns the recognizer.
        unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            )
            .ok()
            .unwrap();
        }
        let on_heard = std::sync::Arc::new(|_: Heard| {});
        for _ in 0..2 {
            let started = std::time::Instant::now();
            let ended = listen(std::sync::Arc::clone(&on_heard), Duration::from_secs(2)).unwrap();
            assert_eq!(ended, None);
            assert!(started.elapsed() < Duration::from_secs(8));
        }
    }

    #[test]
    fn low_confidence_acts_only_above_the_floor() {
        assert!(accepted(SpeechRecognitionConfidence::High, 0.0));
        assert!(accepted(SpeechRecognitionConfidence::Medium, 0.0));
        assert!(accepted(SpeechRecognitionConfidence::Low, 0.13));
        assert!(!accepted(SpeechRecognitionConfidence::Low, 0.05));
        assert!(!accepted(SpeechRecognitionConfidence::Rejected, 0.5));
    }

    #[test]
    fn retries_back_off_to_ten_minutes() {
        assert_eq!(backoff(0), Duration::from_secs(30));
        assert_eq!(backoff(1), Duration::from_secs(60));
        assert_eq!(backoff(20), Duration::from_secs(600));
    }
}
