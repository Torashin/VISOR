use super::*;
use crate::core::types::PresenceEvidence;
use crate::sense::motion::{MotionReading, MotionRegion};
use crate::sense::person::PersonBox;
use std::sync::mpsc::{Receiver, Sender};

const PRESENT: FaceResult = FaceResult::Face {
    count: 1,
    largest_ratio: 0.3,
};
const QUIET: MotionReading = MotionReading {
    any: false,
    in_region: false,
    large_change_in_region: false,
};
const MOTION: MotionReading = MotionReading { any: true, ..QUIET };
const NEARBY: MotionReading = MotionReading {
    any: true,
    in_region: true,
    large_change_in_region: false,
};
const DEPARTURE: MotionReading = MotionReading {
    large_change_in_region: true,
    ..NEARBY
};
const FACE_BOX: MotionRegion = MotionRegion {
    x: 0.2,
    y: 0.2,
    width: 0.3,
    height: 0.3,
};

const TORSO: [PersonBox; 1] = [PersonBox {
    x: 0.2,
    y: 0.4,
    w: 0.5,
    h: 0.6,
    score: 0.9,
}];

#[derive(Clone, Copy)]
struct Frame {
    id: u64,
    motion: Option<MotionReading>,
    face: FaceResult,
    torso: bool,
}

#[derive(Default)]
struct Stream {
    latest: Option<Frame>,
    notifier: Option<Arc<dyn Fn() + Send + Sync>>,
    detections: Vec<Option<u64>>,
    opens: usize,
    closes: usize,
}

#[derive(Default)]
struct MotionCamera {
    stream: Arc<Mutex<Stream>>,
    person_enabled: bool,
    torso: bool,
}

impl MotionCamera {
    fn new(stream: Arc<Mutex<Stream>>) -> Self {
        Self {
            stream,
            ..Self::default()
        }
    }

    fn detect(&mut self, frame: Option<Frame>) -> FaceResult {
        self.torso = frame.is_some_and(|f| f.torso);
        self.stream
            .lock()
            .unwrap()
            .detections
            .push(frame.map(|f| f.id));
        frame.map_or(FaceResult::Unknown, |f| f.face)
    }
}

impl Camera for MotionCamera {
    fn open(&mut self) {
        self.stream.lock().unwrap().opens += 1;
    }

    fn close(&mut self) {
        let mut stream = self.stream.lock().unwrap();
        stream.closes += 1;
        stream.latest = None;
    }

    fn probe(&mut self) -> FaceResult {
        let frame = self.stream.lock().unwrap().latest.take();
        self.detect(frame)
    }

    fn set_frame_notifier(&mut self, notify: Arc<dyn Fn() + Send + Sync>) {
        self.stream.lock().unwrap().notifier = Some(notify);
    }

    fn probe_motion(
        &mut self,
        region: Option<MotionRegion>,
        decide: &mut dyn FnMut(Option<MotionReading>) -> bool,
    ) -> Option<FaceResult> {
        let frame = self.stream.lock().unwrap().latest.take()?;
        if frame.motion.is_some_and(|m| m.in_region) {
            assert_eq!(region, Some(FACE_BOX));
        }
        decide(frame.motion).then(|| self.detect(Some(frame)))
    }

    fn last_face_region(&self) -> Option<MotionRegion> {
        Some(FACE_BOX)
    }

    fn set_person_detector(&mut self, enabled: bool) {
        self.person_enabled = enabled;
    }

    fn person_boxes(&self) -> Option<&[PersonBox]> {
        (self.person_enabled && self.torso).then_some(&TORSO)
    }
}

fn write_frame(
    stream: &Arc<Mutex<Stream>>,
    id: u64,
    motion: Option<MotionReading>,
    face: FaceResult,
) {
    offer_frame(
        stream,
        Frame {
            id,
            motion,
            face,
            torso: false,
        },
    );
}

fn offer_frame(stream: &Arc<Mutex<Stream>>, frame: Frame) {
    let notify = {
        let mut stream = stream.lock().unwrap();
        stream.latest = Some(frame);
        stream.notifier.clone().unwrap()
    };
    notify();
}

struct Fixture {
    engine: Engine,
    idle: Arc<FakeIdle>,
    stream: Arc<Mutex<Stream>>,
    start: Instant,
    tx: Arc<Sender<Command>>,
    rx: Receiver<Command>,
}

impl Fixture {
    fn new(cfg: Config) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = Arc::new(tx);
        let idle = Arc::new(FakeIdle::new(Duration::from_secs(999)));
        let stream = Arc::new(Mutex::new(Stream::default()));
        let engine = Engine::new(
            cfg,
            idle.clone(),
            Box::new(MotionCamera::new(stream.clone())),
            Box::new(SpyDisplay::new()),
        )
        .with_frame_events(Arc::downgrade(&tx));
        Self {
            engine,
            idle,
            stream,
            start: Instant::now(),
            tx,
            rx,
        }
    }

    fn frame(&mut self, ms: u64, motion: Option<MotionReading>, face: FaceResult) -> State {
        self.send_frame(Frame {
            id: ms,
            motion,
            face,
            torso: false,
        })
    }

    fn send_frame(&mut self, frame: Frame) -> State {
        offer_frame(&self.stream, frame);
        assert_eq!(self.rx.try_recv().unwrap(), Command::CameraFrame);
        self.engine
            .on_camera_frame(self.start + Duration::from_millis(frame.id))
    }

    fn poll(&mut self, ms: u64) -> State {
        self.engine
            .scheduled_tick(self.start + Duration::from_millis(ms))
    }

    fn detected(&self) -> Vec<Option<u64>> {
        self.stream.lock().unwrap().detections.clone()
    }
}

fn short_ladder() -> Config {
    let mut cfg = Config::default();
    cfg.presence.sample_interval = Duration::from_millis(500);
    cfg.presence.dim_after = Duration::from_millis(500);
    cfg.presence.away_after = Duration::from_millis(700);
    cfg
}

fn dim_empty_scene(f: &mut Fixture) {
    assert_eq!(f.poll(0), State::Watching);
    f.frame(100, Some(MOTION), FaceResult::NoFace);
    f.frame(200, Some(QUIET), FaceResult::NoFace);
    f.frame(500, Some(QUIET), FaceResult::NoFace);
    assert_eq!(f.frame(610, Some(QUIET), FaceResult::NoFace), State::Dimmed);
}

#[test]
fn a_lateral_arrival_wakes_from_the_exact_motion_frame() {
    let mut f = Fixture::new(short_ladder());
    dim_empty_scene(&mut f);

    assert_eq!(f.frame(700, Some(MOTION), PRESENT), State::Watching);
    assert_eq!(f.detected(), vec![Some(100), Some(610), Some(700)]);
    assert_eq!(
        f.engine.machine.wake_event(),
        Some(WakeEvent::Woke {
            from: State::Dimmed
        })
    );
    assert_eq!(
        f.engine
            .on_camera_frame(f.start + Duration::from_millis(701)),
        State::Watching
    );
    assert_eq!(f.detected().len(), 3);
    assert_eq!(f.frame(825, Some(QUIET), PRESENT), State::Watching);
    assert_eq!(
        f.engine.machine.wake_event(),
        Some(WakeEvent::Confirmed {
            from: State::Dimmed
        })
    );
}

#[test]
fn a_shoulder_can_trigger_a_second_look_without_waking_the_screen() {
    let mut f = Fixture::new(short_ladder());
    dim_empty_scene(&mut f);
    assert_eq!(
        f.frame(700, Some(MOTION), FaceResult::NoFace),
        State::Dimmed
    );
    assert_eq!(f.frame(825, Some(QUIET), PRESENT), State::Watching);
    assert_eq!(
        f.detected(),
        vec![Some(100), Some(610), Some(700), Some(825)]
    );
}

#[test]
fn a_torso_on_the_trigger_frame_wakes_only_in_person_mode() {
    for (detector, expected) in [
        ("person", State::Watching),
        ("face", State::Dimmed),
        ("both", State::Dimmed),
    ] {
        let mut cfg = short_ladder();
        cfg.presence.detector = detector.into();
        let mut f = Fixture::new(cfg);
        dim_empty_scene(&mut f);

        let trigger = Frame {
            id: 700,
            motion: Some(MOTION),
            face: FaceResult::NoFace,
            torso: true,
        };
        assert_eq!(f.send_frame(trigger), expected, "{detector}");
        assert_eq!(f.detected().last(), Some(&Some(700)));
        if detector == "person" {
            f.send_frame(Frame {
                id: 825,
                motion: Some(QUIET),
                ..trigger
            });
            assert_eq!(
                f.engine.machine.wake_event(),
                Some(WakeEvent::Confirmed {
                    from: State::Dimmed
                })
            );
        }
    }
}

#[test]
fn an_empty_scene_still_gets_periodic_detection() {
    let mut f = Fixture::new(Config::default());
    f.poll(0);
    f.frame(100, Some(MOTION), FaceResult::NoFace);
    for ms in [500, 900, 1300, 1700, 2000] {
        f.frame(ms, Some(QUIET), PRESENT);
    }
    assert_eq!(f.detected(), vec![Some(100)]);
    f.frame(2100, Some(QUIET), PRESENT);
    assert_eq!(f.detected(), vec![Some(100), Some(2100)]);
}

#[test]
fn the_away_fallback_is_twice_the_configured_away_interval() {
    let mut cfg = short_ladder();
    cfg.presence.away_sample = Duration::from_millis(200);
    let mut f = Fixture::new(cfg);
    dim_empty_scene(&mut f);
    assert_eq!(f.frame(1110, Some(QUIET), FaceResult::NoFace), State::Away);
    f.frame(1310, Some(QUIET), PRESENT);
    assert_eq!(f.detected().last(), Some(&Some(1110)));
    assert_eq!(f.frame(1510, Some(QUIET), PRESENT), State::Watching);
    assert_eq!(f.detected().last(), Some(&Some(1510)));
}

#[test]
fn occupied_motion_extends_a_bounded_interval_and_departure_brings_the_check_forward() {
    let mut f = Fixture::new(Config::default());
    f.poll(0);
    f.frame(100, Some(MOTION), PRESENT);
    f.frame(225, Some(QUIET), PRESENT);
    f.frame(400, Some(NEARBY), PRESENT);
    for ms in (600..4100).step_by(300) {
        f.frame(ms, Some(QUIET), PRESENT);
    }
    assert_eq!(f.detected(), vec![Some(100), Some(225)]);
    f.frame(4225, Some(QUIET), PRESENT);
    assert_eq!(f.detected(), vec![Some(100), Some(225), Some(4225)]);

    f.frame(4300, Some(DEPARTURE), FaceResult::NoFace);
    assert_eq!(f.detected().last(), Some(&Some(4225)));
    f.frame(4525, Some(QUIET), FaceResult::NoFace);
    assert_eq!(f.detected().last(), Some(&Some(4525)));
    assert_eq!(f.engine.state(), State::Watching);
}

#[test]
fn a_stationary_user_gets_the_normal_detection_interval() {
    let mut f = Fixture::new(Config::default());
    f.poll(0);
    f.frame(100, Some(MOTION), PRESENT);
    f.frame(225, Some(QUIET), PRESENT);
    for ms in (400..2200).step_by(300) {
        f.frame(ms, Some(QUIET), PRESENT);
    }
    f.frame(2225, Some(QUIET), PRESENT);
    assert_eq!(f.detected(), vec![Some(100), Some(225), Some(2225)]);
    assert_eq!(f.engine.state(), State::Watching);
}

#[test]
fn missing_frames_restore_the_normal_camera_fault_path() {
    let mut f = Fixture::new(Config::default());
    f.poll(0);
    f.frame(100, Some(MOTION), PRESENT);
    f.frame(225, Some(QUIET), PRESENT);
    f.frame(400, Some(NEARBY), PRESENT);

    assert_eq!(f.poll(2399), State::Watching);
    assert_eq!(f.stream.lock().unwrap().opens, 1);
    assert_eq!(f.poll(2400), State::Watching);
    assert_eq!(f.detected().last(), Some(&None));
    assert_eq!(f.stream.lock().unwrap().opens, 2);
}

#[test]
fn a_slow_but_healthy_stream_has_time_to_deliver_the_next_frame() {
    let mut f = Fixture::new(short_ladder());
    f.poll(0);
    f.frame(100, Some(MOTION), PRESENT);
    for ms in [1100, 2100, 3100] {
        assert_eq!(f.poll(ms - 1), State::Watching);
        assert_eq!(f.frame(ms, Some(QUIET), PRESENT), State::Watching);
    }
    assert_eq!(
        f.detected(),
        vec![Some(100), Some(1100), Some(2100), Some(3100)]
    );
    assert_eq!(f.stream.lock().unwrap().opens, 1);
}

#[test]
fn the_default_cadence_allows_a_frame_every_second_and_a_half() {
    let mut f = Fixture::new(Config::default());
    f.poll(0);
    f.frame(100, Some(MOTION), PRESENT);
    for ms in [1600, 3100, 4600, 6100] {
        assert_eq!(f.poll(ms - 1), State::Watching);
        f.frame(ms, Some(QUIET), PRESENT);
    }
    assert_eq!(f.detected(), vec![Some(100), Some(3100), Some(6100)]);
    assert_eq!(f.stream.lock().unwrap().opens, 1);
}

#[test]
fn watchdog_grace_starts_after_a_slow_detector_finishes() {
    let start = Instant::now();
    let finish = start + Duration::from_secs(2);
    let cadence = Duration::from_secs(1);
    let mut schedule = MotionSchedule::default();
    assert!(schedule.frame(start, Some(MOTION), cadence, cadence));
    schedule.probed(start, PresenceEvidence::Empty, None);
    schedule.finish_processing(start, finish);
    assert_eq!(
        schedule.timer_deadline(cadence),
        Some(finish + Duration::from_millis(1250))
    );
}

#[test]
fn unsupported_motion_restores_the_normal_camera_cadence() {
    let mut f = Fixture::new(Config::default());
    f.poll(0);
    assert_eq!(f.frame(100, None, PRESENT), State::Watching);
    assert_eq!(f.detected(), vec![]);
    f.frame(2000, None, PRESENT);
    assert_eq!(f.detected(), vec![Some(2000)]);
}

#[test]
fn user_input_closes_the_camera_without_waiting_for_a_detection() {
    let mut f = Fixture::new(Config::default());
    f.poll(0);
    f.frame(100, Some(MOTION), FaceResult::NoFace);
    f.idle.set(Duration::ZERO);
    assert_eq!(f.frame(150, Some(MOTION), PRESENT), State::Active);
    assert_eq!(f.stream.lock().unwrap().closes, 1);
    assert_eq!(f.detected(), vec![Some(100)]);
}

#[test]
fn preview_uses_its_own_timer_and_ignores_motion_notifications() {
    let mut f = Fixture::new(Config::default());
    f.engine.set_preview_hold(true);
    assert_eq!(f.frame(100, Some(MOTION), PRESENT), State::Active);
    assert_eq!(f.detected(), vec![]);
    assert_eq!(f.poll(200), State::Active);
    assert_eq!(f.detected(), vec![Some(100)]);
    f.engine.set_preview_hold(false);
    assert_eq!(f.stream.lock().unwrap().closes, 1);
}

#[test]
fn a_burst_has_a_quiet_tail_and_persistent_motion_cannot_rearm_it() {
    let t = Instant::now();
    let at = |ms| t + Duration::from_millis(ms);
    let cadence = Duration::from_secs(2);
    let mut schedule = MotionSchedule::default();
    schedule.start(t);
    assert!(schedule.frame(at(100), Some(MOTION), cadence, cadence));
    schedule.probed(at(100), PresenceEvidence::Empty, None);
    assert!(!schedule.frame(at(200), Some(QUIET), cadence, cadence));
    assert!(schedule.frame(at(225), Some(QUIET), cadence, cadence));
    schedule.probed(at(225), PresenceEvidence::Empty, None);
    for ms in (350..1100).step_by(125) {
        if schedule.frame(at(ms), Some(MOTION), cadence, cadence) {
            schedule.probed(at(ms), PresenceEvidence::Empty, None);
        }
    }
    for ms in (1100..2100).step_by(100) {
        assert!(
            !schedule.frame(at(ms), Some(MOTION), cadence, cadence),
            "at {ms} ms"
        );
    }
    assert!(!schedule.frame(at(2100), Some(QUIET), cadence, cadence));
    assert!(!schedule.frame(at(2400), Some(QUIET), cadence, cadence));
    assert!(schedule.frame(at(2410), Some(MOTION), cadence, cadence));
}

#[test]
fn slow_processing_of_continuous_motion_does_not_rearm_the_burst() {
    let start = Instant::now();
    let cadence = Duration::from_secs(2);
    let mut schedule = MotionSchedule::default();
    for (frame, ms) in (0..=2100).step_by(350).enumerate() {
        let now = start + Duration::from_millis(ms);
        let detect = schedule.frame(now, Some(MOTION), cadence, cadence);
        assert_eq!(detect, frame < 3, "at {ms} ms");
        if detect {
            schedule.probed(now, PresenceEvidence::Empty, None);
        }
    }
}

#[test]
fn frame_notifications_coalesce_with_the_latest_capture() {
    let mut f = Fixture::new(Config::default());
    f.poll(0);
    for id in 1..=20 {
        write_frame(&f.stream, id, Some(MOTION), PRESENT);
    }
    assert_eq!(f.rx.try_recv().unwrap(), Command::CameraFrame);
    assert!(f.rx.try_recv().is_err());
    f.engine
        .on_camera_frame(f.start + Duration::from_millis(100));
    assert_eq!(f.detected(), vec![Some(20)]);
    drop(f.tx);
    assert!(matches!(
        f.rx.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Disconnected),
    ));
}

#[test]
fn the_run_loop_handles_frame_wakes_and_input_under_a_stream_of_notifications() {
    let (tx, rx) = std::sync::mpsc::channel();
    let tx = Arc::new(tx);
    let frame_tx = Arc::downgrade(&tx);
    let status = Arc::new(AtomicU8::new(State::Active.as_u8()));
    let running_status = status.clone();
    let stream = Arc::new(Mutex::new(Stream::default()));
    let camera_stream = stream.clone();
    let idle = Arc::new(FakeIdle::new(Duration::from_secs(999)));
    let engine_idle = idle.clone();
    let thread = std::thread::spawn(move || {
        let mut cfg = short_ladder();
        cfg.presence.away_after = Duration::from_secs(45);
        Engine::new(
            cfg,
            engine_idle,
            Box::new(MotionCamera::new(camera_stream)),
            Box::new(SpyDisplay::new()),
        )
        .with_frame_events(frame_tx)
        .run(rx, running_status, Arc::new(Mutex::new(None)));
    });

    let wait_state = |expected| {
        let deadline = Instant::now() + Duration::from_secs(2);
        while State::from_u8(status.load(Ordering::Relaxed)) != expected
            && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        State::from_u8(status.load(Ordering::Relaxed))
    };

    let watching = wait_state(State::Watching);
    for id in 1..=99 {
        write_frame(&stream, id, Some(QUIET), FaceResult::NoFace);
        if State::from_u8(status.load(Ordering::Relaxed)) == State::Dimmed {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let dimmed = wait_state(State::Dimmed);
    write_frame(&stream, 100, Some(MOTION), PRESENT);
    let woke = wait_state(State::Watching);
    idle.set(Duration::ZERO);
    let active = wait_state(State::Active);
    drop(tx);
    thread.join().unwrap();
    assert_eq!(watching, State::Watching);
    assert_eq!(dimmed, State::Dimmed);
    assert_eq!(woke, State::Watching);
    assert_eq!(active, State::Active);
    assert!(stream.lock().unwrap().detections.contains(&Some(100)));
}
