//! Hardware test: listens to the default microphone for 25 s and prints what
//! it hears. Say "connect Muso" or "disconnect Muso" while it runs.
//!
//!     cargo test --test voice -- --ignored --nocapture

#[test]
#[ignore = "needs a microphone and someone to speak"]
fn listens_for_speaker_commands() {
    let _ = tracing_subscriber::fmt().with_env_filter("info").try_init();
    let (tx, rx) = std::sync::mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    visor::sense::voice::spawn(move |heard| {
        let _ = tx.lock().unwrap().send(heard);
    })
    .unwrap();
    println!("listening for 25 s: say \"connect Muso\" or \"disconnect Muso\"");
    let end = std::time::Instant::now() + std::time::Duration::from_secs(25);
    while let Some(left) = end.checked_duration_since(std::time::Instant::now()) {
        if let Ok(heard) = rx.recv_timeout(left) {
            println!("command: {heard:?}");
        }
    }
}
