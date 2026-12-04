use std::sync::Arc;
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};
use visor::core::types::FaceResult;
use visor::sense::camera::{Camera, CaptureState, CaptureStatus, WinRtCamera};

#[test]
#[ignore = "requires a webcam; opens it briefly without changing the display"]
fn fresh_frame_events_feed_motion_and_both_detector_modes() {
    let _ = tracing_subscriber::fmt().with_test_writer().try_init();
    let (frame_tx, frame_rx) = sync_channel(1);
    let status = CaptureStatus::default();
    let mut camera = WinRtCamera::new("").with_capture_status(status.clone());
    camera.set_frame_notifier(Arc::new(move || {
        let _ = frame_tx.try_send(());
    }));
    camera.open();
    assert_eq!(status.get(), CaptureState::Streaming);

    let deadline = Instant::now() + Duration::from_secs(3);
    let mut motion_samples = 0;
    while frame_rx
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .is_ok()
    {
        if Instant::now() >= deadline {
            break;
        }
        let result = camera.probe_motion(None, &mut |reading| {
            motion_samples += usize::from(reading.is_some());
            false
        });
        assert_eq!(result, None);
    }
    println!("usable motion samples in 3 s: {motion_samples}");
    assert!(motion_samples >= 2, "need two fresh frames to compare");

    for person in [false, true] {
        camera.set_face_detection(!person);
        camera.set_person_detector(person);
        let deadline = Instant::now() + Duration::from_secs(3);
        let detected = loop {
            if frame_rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .is_err()
                || Instant::now() >= deadline
            {
                break false;
            }
            if let Some(result) = camera.probe_motion(None, &mut |_| true) {
                assert_ne!(result, FaceResult::Unknown);
                if person {
                    assert!(camera.person_boxes().is_some());
                    assert_eq!(result, FaceResult::NoFace);
                    assert!(camera.last_face_region().is_none());
                }
                println!("same-frame probe completed with person mode {person}");
                break true;
            }
        };
        assert!(
            detected,
            "no usable detector probe with person mode {person}"
        );
    }

    camera.close();
    assert_eq!(status.get(), CaptureState::Closed);
}
