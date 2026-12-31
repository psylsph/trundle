//! The Stage 3 trainer (implementation-plan §6): everything about driving an
//! FTMS machine except the radio, which sits behind [`Link`]. So the whole
//! state machine is tested against the simulator's bytes, faults included.
//!
//! Connect → request control → start → send the gradient. One Control Point
//! command is outstanding at a time and only the latest gradient is sent. If
//! the trainer goes quiet or away, power is held for 1 s and faded over 2 s
//! while reconnecting after 1, 2, 5 then 10 s; control is then taken again and
//! the gradient resent. A first connection that drops is tried again too: the
//! link can fall over moments after it comes up when the signal is weak.

use std::future::Future;
use std::time::Duration;

use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::ftms::{
    ControlCommand, MachineStatus, ResultCode, SimParams, decode_bike_data,
    decode_control_response, decode_machine_status,
};
use crate::sim::Telemetry;
use crate::{Trainer, TrainerError, TrainerInfo, TrainerStatus};

/// Anything above this is a glitch, not a rider (§5 "2,500 W spike").
pub const MAX_PLAUSIBLE_W: f64 = 2000.0;
/// Bike Data silence that counts as a lost trainer (§6.1).
const WATCHDOG: Duration = Duration::from_secs(3);
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(5);
const REFUSED_RETRY: Duration = Duration::from_secs(2);
const BACKOFF_S: [u64; 4] = [1, 2, 5, 10];
/// Tries at the first connection before reporting a radio failure.
const FIRST_TRIES: u32 = 3;
const FIRST_RETRY: Duration = Duration::from_secs(1);
const HOLD_S: f64 = 1.0;
const FADE_S: f64 = 2.0;
const TICK: Duration = Duration::from_millis(100);
/// Longest the first connection may take, and the goodbye.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(40);
const DISCONNECT_TIMEOUT: Duration = Duration::from_secs(4);

/// What arrives from the machine.
#[derive(Debug, Clone, PartialEq)]
pub enum LinkEvent {
    BikeData(Vec<u8>),
    Status(Vec<u8>),
    Response(Vec<u8>),
    Gone,
}

/// What a connection tells us about the machine.
#[derive(Debug, Clone)]
pub struct LinkInfo {
    pub name: String,
    /// Supported Inclination Range, percent, when the machine reports it.
    pub incline_pct: Option<(f64, f64)>,
    /// Supported Power Range, watts, likewise.
    pub power_w: Option<(f64, f64)>,
}

/// What the trainer is to do: be a hill, or hold a power (ERG).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Want {
    Hill(SimParams),
    /// Watts.
    Power(f64),
}

impl Want {
    pub fn command(self) -> ControlCommand {
        match self {
            Want::Hill(params) => ControlCommand::SetSimulation(params),
            Want::Power(watts) => ControlCommand::SetTargetPower(watts.round() as i16),
        }
    }
}

impl From<SimParams> for Want {
    fn from(params: SimParams) -> Self {
        Want::Hill(params)
    }
}

/// The radio, or a stand-in.
pub trait Link: Send + 'static {
    /// Find, connect and subscribe.
    fn open(
        &mut self,
    ) -> impl Future<Output = Result<(LinkInfo, mpsc::Receiver<LinkEvent>), TrainerError>> + Send;
    /// Write to the Control Point.
    fn write(&mut self, bytes: &[u8]) -> impl Future<Output = Result<(), TrainerError>> + Send;
    fn close(&mut self) -> impl Future<Output = ()> + Send;
}

/// Bytes in either direction, for the debug panel.
#[derive(Debug, Clone, PartialEq)]
pub struct Wire {
    /// `true` = app → trainer.
    pub to: bool,
    /// A Machine Status notification.
    pub status: bool,
    pub bytes: Vec<u8>,
}

/// Drop implausible power readings, keeping the last good one.
pub fn plausible_power(reading_w: f64, last_w: f64) -> f64 {
    if (0.0..=MAX_PLAUSIBLE_W).contains(&reading_w) {
        reading_w
    } else {
        last_w
    }
}

/// Power `since_s` after the trainer was lost: hold, then fade to nothing.
pub fn faded_power(last_w: f64, since_s: f64) -> f64 {
    last_w * (1.0 - (since_s - HOLD_S) / FADE_S).clamp(0.0, 1.0)
}

struct Shared {
    want: watch::Receiver<Want>,
    telemetry: watch::Sender<Telemetry>,
    /// What the rider should be told, if anything.
    problem: watch::Sender<Option<String>>,
    /// It will not hold a power.
    no_erg: watch::Sender<bool>,
    wire: mpsc::Sender<Wire>,
}

/// One live connection's command bookkeeping.
#[derive(Default)]
struct Control {
    held: bool,
    started: bool,
    sent: Option<Want>,
    outstanding: Option<(u8, Instant)>,
    not_before: Option<Instant>,
}

impl Control {
    fn next(&self, want: Want) -> Option<ControlCommand> {
        if self.outstanding.is_some() || self.not_before.is_some_and(|t| Instant::now() < t) {
            None
        } else if !self.held {
            Some(ControlCommand::RequestControl)
        } else if !self.started {
            Some(ControlCommand::Start)
        } else if self.sent != Some(want) {
            Some(want.command())
        } else {
            None
        }
    }

    fn refused(&mut self) {
        *self = Control {
            not_before: Some(Instant::now() + REFUSED_RETRY),
            ..Control::default()
        };
    }
}

async fn send<L: Link>(
    link: &mut L,
    shared: &Shared,
    control: &mut Control,
    command: ControlCommand,
) -> Result<(), TrainerError> {
    let bytes = command.encode()?;
    let _ = shared.wire.try_send(Wire {
        to: true,
        status: false,
        bytes: bytes.clone(),
    });
    control.outstanding = Some((bytes[0], Instant::now()));
    link.write(&bytes).await
}

/// Act on a Control Point reply. `Err` means control was refused.
fn answered(shared: &Shared, control: &mut Control, bytes: &[u8]) -> Result<(), TrainerError> {
    // A malformed reply is ignored; the timeout covers it.
    let Ok(resp) = decode_control_response(bytes) else {
        return Ok(());
    };
    if control.outstanding.map(|(op, _)| op) != Some(resp.request_op) {
        return Ok(());
    }
    control.outstanding = None;
    match resp.result {
        ResultCode::Success => {
            match resp.request_op {
                0x00 => control.held = true,
                0x07 => control.started = true,
                _ => {}
            }
            Ok(())
        }
        ResultCode::ControlNotPermitted => {
            control.refused();
            Err(TrainerError::ControlNotPermitted)
        }
        // Start on an already-started bike may be refused; anything else the
        // machine will not do is not worth repeating.
        _ => {
            match resp.request_op {
                0x07 => control.started = true,
                0x05 => {
                    let _ = shared.no_erg.send(true);
                }
                _ => {}
            }
            Ok(())
        }
    }
}

/// Drive one connection until it fails or we are told to stop.
/// Returns true when stopping on request.
async fn ride<L: Link>(
    link: &mut L,
    shared: &mut Shared,
    events: &mut mpsc::Receiver<LinkEvent>,
    stop: &mut oneshot::Receiver<()>,
    ready: &mut Option<oneshot::Sender<Result<LinkInfo, TrainerError>>>,
    info: &LinkInfo,
) -> bool {
    let mut control = Control::default();
    let mut last_data = Instant::now();
    let mut tick = tokio::time::interval(TICK);
    loop {
        let want = *shared.want.borrow();
        if let Some(command) = control.next(want) {
            if command == want.command() {
                control.sent = Some(want);
            }
            if send(link, shared, &mut control, command).await.is_err() {
                return false;
            }
        }
        if control.started
            && let Some(tx) = ready.take()
        {
            let _ = tx.send(Ok(info.clone()));
        }
        tokio::select! {
            _ = &mut *stop => {
                park(link, shared, events).await;
                return true;
            }
            event = events.recv() => match event {
                None | Some(LinkEvent::Gone) => return false,
                Some(LinkEvent::BikeData(bytes)) => {
                    let _ = shared.wire.try_send(Wire { to: false, status: false, bytes: bytes.clone() });
                    // Malformed frames are logged above and otherwise ignored.
                    if let Ok(data) = decode_bike_data(&bytes) {
                        last_data = Instant::now();
                        shared.telemetry.send_modify(|t| {
                            if let Some(w) = data.instantaneous_power_w {
                                t.power_w = plausible_power(f64::from(w), t.power_w);
                            }
                            if let Some(c) = data.instantaneous_cadence_rpm {
                                t.cadence_rpm = c;
                            }
                            if let Some(kmh) = data.speed_kmh {
                                t.speed_mps = kmh / 3.6;
                            }
                            t.connected = true;
                        });
                    }
                }
                Some(LinkEvent::Status(bytes)) => {
                    let _ = shared.wire.try_send(Wire { to: false, status: true, bytes: bytes.clone() });
                    if decode_machine_status(&bytes) == Ok(MachineStatus::ControlPermissionLost) {
                        control.refused();
                        let _ = shared.problem.send(Some(TrainerError::ControlNotPermitted.to_string()));
                    }
                }
                Some(LinkEvent::Response(bytes)) => {
                    let _ = shared.wire.try_send(Wire { to: false, status: false, bytes: bytes.clone() });
                    match answered(shared, &mut control, &bytes) {
                        Ok(()) if control.started => {
                            shared.problem.send_if_modified(|p| p.take().is_some());
                        }
                        Ok(()) => {}
                        Err(e) => {
                            // On first connect, say so rather than retrying.
                            if let Some(tx) = ready.take() {
                                let _ = tx.send(Err(e));
                                return true;
                            }
                            let _ = shared.problem.send(Some(e.to_string()));
                        }
                    }
                }
            },
            _ = shared.want.changed() => {}
            _ = tick.tick() => {
                if control.outstanding.is_some_and(|(_, at)| at.elapsed() > RESPONSE_TIMEOUT) {
                    control.outstanding = None;
                    control.sent = None;
                }
                if last_data.elapsed() > WATCHDOG {
                    return false;
                }
            }
        }
    }
}

/// Leave the trainer flat before letting go (§3, §6).
async fn park<L: Link>(link: &mut L, shared: &Shared, events: &mut mpsc::Receiver<LinkEvent>) {
    let mut control = Control::default();
    if send(
        link,
        shared,
        &mut control,
        ControlCommand::SetSimulation(SimParams::default()),
    )
    .await
    .is_ok()
    {
        // Give the reply a moment so the write is not cut off.
        let _ = tokio::time::timeout(Duration::from_secs(1), async {
            while let Some(event) = events.recv().await {
                if matches!(event, LinkEvent::Response(_)) {
                    break;
                }
            }
        })
        .await;
    }
}

async fn run<L: Link>(
    mut link: L,
    mut shared: Shared,
    mut stop: oneshot::Receiver<()>,
    ready: oneshot::Sender<Result<LinkInfo, TrainerError>>,
) {
    let mut ready = Some(ready);
    let mut attempt = 0;
    let mut first_tries = 0;
    let mut lost: Option<(Instant, f64)> = None;
    loop {
        let failed = match link.open().await {
            Ok((info, mut events)) => {
                attempt = 0;
                let stopped = ride(
                    &mut link,
                    &mut shared,
                    &mut events,
                    &mut stop,
                    &mut ready,
                    &info,
                )
                .await;
                link.close().await;
                if stopped {
                    break;
                }
                if ready.is_none() {
                    lost = Some((Instant::now(), shared.telemetry.borrow().power_w));
                }
                TrainerError::NotConnected
            }
            Err(e) => {
                link.close().await;
                if ready.is_none() {
                    let _ = shared.problem.send(Some(e.to_string()));
                }
                e
            }
        };
        // Never had control yet: retry a dropped link a little, report the rest.
        if ready.is_some() {
            first_tries += 1;
            let dropped = matches!(failed, TrainerError::Ble(_) | TrainerError::NotConnected);
            if !dropped || first_tries == FIRST_TRIES {
                if let Some(tx) = ready.take() {
                    let _ = tx.send(Err(failed));
                }
                break;
            }
            tokio::select! {
                _ = &mut stop => return,
                _ = tokio::time::sleep(FIRST_RETRY) => continue,
            }
        }
        // Back off, fading the power as we wait.
        let wait = Duration::from_secs(BACKOFF_S[attempt.min(BACKOFF_S.len() - 1)]);
        attempt += 1;
        shared
            .problem
            .send_if_modified(|p| p.replace("trainer connection lost".into()).is_none());
        let until = Instant::now() + wait;
        while Instant::now() < until {
            if let Some((at, watts)) = lost {
                shared.telemetry.send_modify(|t| {
                    t.power_w = faded_power(watts, at.elapsed().as_secs_f64());
                    t.cadence_rpm = 0.0;
                    t.connected = false;
                });
            }
            tokio::select! {
                _ = &mut stop => return,
                _ = tokio::time::sleep(TICK) => {}
            }
        }
    }
}

struct Task {
    stop: oneshot::Sender<()>,
    handle: JoinHandle<()>,
}

/// A real (or stand-in) FTMS trainer behind the [`Trainer`] trait.
pub struct FtmsTrainer<L: Link> {
    link: Option<L>,
    task: Option<Task>,
    want: watch::Sender<Want>,
    telemetry: watch::Receiver<Telemetry>,
    problem: watch::Receiver<Option<String>>,
    no_erg: watch::Receiver<bool>,
    wire: mpsc::Receiver<Wire>,
    shared: Option<Shared>,
    incline_pct: Option<(f64, f64)>,
    power_w: Option<(f64, f64)>,
}

impl<L: Link> FtmsTrainer<L> {
    pub fn new(link: L) -> Self {
        let (want, want_rx) = watch::channel(Want::Hill(SimParams::default()));
        let (telemetry_tx, telemetry) = watch::channel(Telemetry::default());
        let (problem_tx, problem) = watch::channel(None);
        let (no_erg_tx, no_erg) = watch::channel(false);
        let (wire_tx, wire) = mpsc::channel(64);
        Self {
            link: Some(link),
            task: None,
            want,
            telemetry,
            problem,
            no_erg,
            wire,
            shared: Some(Shared {
                want: want_rx,
                telemetry: telemetry_tx,
                problem: problem_tx,
                no_erg: no_erg_tx,
                wire: wire_tx,
            }),
            incline_pct: None,
            power_w: None,
        }
    }

    /// Ask for a hill or a power; the latest wins.
    pub fn want(&self, want: impl Into<Want>) {
        let want = match (want.into(), self.power_w) {
            (Want::Power(watts), Some((least, most))) => Want::Power(watts.clamp(least, most)),
            (want, _) => want,
        };
        self.want.send_if_modified(|current| {
            let changed = *current != want;
            *current = want;
            changed
        });
    }

    pub fn latest(&self) -> Telemetry {
        *self.telemetry.borrow()
    }

    pub fn problem(&self) -> Option<String> {
        self.problem.borrow().clone()
    }

    /// Asked to hold a power, it said that it cannot.
    pub fn no_erg(&self) -> bool {
        *self.no_erg.borrow()
    }

    pub fn incline_pct(&self) -> Option<(f64, f64)> {
        self.incline_pct
    }

    /// Messages since the last call.
    pub fn drain_wire(&mut self) -> Vec<Wire> {
        std::iter::from_fn(|| self.wire.try_recv().ok()).collect()
    }
}

impl<L: Link> Trainer for FtmsTrainer<L> {
    async fn connect(&mut self) -> Result<TrainerInfo, TrainerError> {
        let (Some(link), Some(shared)) = (self.link.take(), self.shared.take()) else {
            return Err(TrainerError::Ble("already connected once".into()));
        };
        let (stop, stop_rx) = oneshot::channel();
        let (ready_tx, ready) = oneshot::channel();
        let handle = tokio::spawn(run(link, shared, stop_rx, ready_tx));
        self.task = Some(Task { stop, handle });
        let info = match tokio::time::timeout(CONNECT_TIMEOUT, ready).await {
            Ok(answer) => answer.map_err(|_| TrainerError::NotConnected)??,
            Err(_) => {
                let _ = self.disconnect().await;
                return Err(TrainerError::NoAnswer);
            }
        };
        self.incline_pct = info.incline_pct;
        self.power_w = info.power_w;
        Ok(TrainerInfo {
            name: info.name,
            simulated: false,
        })
    }

    async fn set_simulation(&mut self, params: SimParams) -> Result<(), TrainerError> {
        if self.task.is_none() {
            return Err(TrainerError::NotConnected);
        }
        self.want(params);
        Ok(())
    }

    fn telemetry(&self) -> watch::Receiver<Telemetry> {
        self.telemetry.clone()
    }

    fn status(&self) -> TrainerStatus {
        TrainerStatus {
            connected: self.latest().connected,
            simulated: false,
        }
    }

    async fn disconnect(&mut self) -> Result<(), TrainerError> {
        if let Some(task) = self.task.take() {
            let _ = task.stop.send(());
            let abort = task.handle.abort_handle();
            if tokio::time::timeout(DISCONNECT_TIMEOUT, task.handle)
                .await
                .is_err()
            {
                abort.abort();
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::{Fault, SimBike};
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct World {
        written: Vec<Vec<u8>>,
        opens: u32,
        /// Opens that fail before one works, and how.
        bad_opens: u32,
        no_device: bool,
        /// Answers Set Target Power with "not supported".
        no_erg: bool,
    }

    /// The simulator standing in for the radio.
    struct SimLink {
        bike: Arc<Mutex<SimBike>>,
        world: Arc<Mutex<World>>,
        events: Option<mpsc::Sender<LinkEvent>>,
        pump: Option<JoinHandle<()>>,
    }

    impl Link for SimLink {
        async fn open(&mut self) -> Result<(LinkInfo, mpsc::Receiver<LinkEvent>), TrainerError> {
            {
                let mut world = self.world.lock().unwrap();
                world.opens += 1;
                if world.no_device {
                    return Err(TrainerError::NoDevice);
                }
                if world.bad_opens > 0 {
                    world.bad_opens -= 1;
                    return Err(TrainerError::Ble("Not connected".into()));
                }
            }
            let (tx, rx) = mpsc::channel(64);
            self.events = Some(tx.clone());
            let bike = self.bike.clone();
            self.pump = Some(tokio::spawn(async move {
                loop {
                    tokio::time::sleep(TICK).await;
                    let (replies, frame) = {
                        let mut bike = bike.lock().unwrap();
                        let frame = bike.tick(TICK.as_secs_f64());
                        (bike.poll_responses(), frame)
                    };
                    for r in replies {
                        let _ = tx.send(LinkEvent::Response(r)).await;
                    }
                    if let Some(f) = frame {
                        let _ = tx.send(LinkEvent::BikeData(f)).await;
                    }
                }
            }));
            Ok((
                LinkInfo {
                    name: "stand-in".into(),
                    incline_pct: Some((-10.0, 10.0)),
                    power_w: Some((0.0, 600.0)),
                },
                rx,
            ))
        }

        async fn write(&mut self, bytes: &[u8]) -> Result<(), TrainerError> {
            self.world.lock().unwrap().written.push(bytes.to_vec());
            let reply = if bytes[0] == 0x05 && self.world.lock().unwrap().no_erg {
                Some(vec![0x80, 0x05, 0x02])
            } else {
                self.bike.lock().unwrap().control_response(bytes)?
            };
            if let (Some(r), Some(tx)) = (reply, &self.events) {
                let _ = tx.send(LinkEvent::Response(r)).await;
            }
            Ok(())
        }

        async fn close(&mut self) {
            if let Some(pump) = self.pump.take() {
                pump.abort();
            }
        }
    }

    type Rig = (FtmsTrainer<SimLink>, Arc<Mutex<SimBike>>, Arc<Mutex<World>>);

    fn rig() -> Rig {
        let mut bike = SimBike::new(1);
        bike.set_direct_power(200.0);
        let bike = Arc::new(Mutex::new(bike));
        let world = Arc::new(Mutex::new(World::default()));
        let link = SimLink {
            bike: bike.clone(),
            world: world.clone(),
            events: None,
            pump: None,
        };
        (FtmsTrainer::new(link), bike, world)
    }

    async fn after(seconds: f64) {
        tokio::time::sleep(Duration::from_secs_f64(seconds)).await;
    }

    fn gradients(world: &Arc<Mutex<World>>) -> Vec<f64> {
        world
            .lock()
            .unwrap()
            .written
            .iter()
            .filter_map(|b| match ControlCommand::decode(b) {
                Ok(ControlCommand::SetSimulation(p)) => Some(p.grade_pct),
                _ => None,
            })
            .collect()
    }

    fn grade(grade_pct: f64) -> SimParams {
        SimParams {
            grade_pct,
            ..SimParams::default()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn takes_control_rides_and_parks_flat() {
        let (mut t, _bike, world) = rig();
        assert!(!t.connect().await.unwrap().simulated);
        let first: Vec<u8> = world.lock().unwrap().written.iter().map(|b| b[0]).collect();
        assert_eq!(&first[..2], [0x00, 0x07]);
        t.want(grade(4.0));
        after(3.0).await;
        assert!((t.latest().power_w - 200.0).abs() < 15.0);
        assert_eq!(gradients(&world).last(), Some(&4.0));
        t.disconnect().await.unwrap();
        assert_eq!(gradients(&world).last(), Some(&0.0));
    }

    #[tokio::test(start_paused = true)]
    async fn refused_on_connect_is_an_error_the_rider_can_act_on() {
        let (mut t, bike, _world) = rig();
        bike.lock().unwrap().apply_fault(Fault::RefuseControl);
        let err = t.connect().await.unwrap_err();
        assert!(matches!(err, TrainerError::ControlNotPermitted), "{err}");
    }

    #[tokio::test(start_paused = true)]
    async fn first_connection_survives_a_dropped_link() {
        let (mut t, _bike, world) = rig();
        world.lock().unwrap().bad_opens = 2;
        t.connect().await.unwrap();
        assert_eq!(world.lock().unwrap().opens, 3);
        after(3.0).await;
        assert!(t.latest().connected);
        assert_eq!(t.problem(), None);
    }

    #[tokio::test(start_paused = true)]
    async fn first_connection_gives_up_after_three_drops() {
        let (mut t, _bike, world) = rig();
        world.lock().unwrap().bad_opens = 9;
        let err = t.connect().await.unwrap_err();
        assert!(matches!(err, TrainerError::Ble(_)), "{err}");
        assert_eq!(world.lock().unwrap().opens, 3);
    }

    #[tokio::test(start_paused = true)]
    async fn no_trainer_is_reported_without_retrying() {
        let (mut t, _bike, world) = rig();
        world.lock().unwrap().no_device = true;
        let err = t.connect().await.unwrap_err();
        assert!(matches!(err, TrainerError::NoDevice), "{err}");
        assert_eq!(world.lock().unwrap().opens, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn lost_trainer_fades_reconnects_and_gets_the_gradient_again() {
        let (mut t, bike, world) = rig();
        t.connect().await.unwrap();
        t.want(grade(6.0));
        after(3.0).await;
        let sends = gradients(&world).len();
        bike.lock().unwrap().apply_fault(Fault::Disconnect);
        after(3.5).await;
        assert!(!t.latest().connected);
        assert!(t.problem().is_some());
        after(20.0).await;
        assert!(t.latest().connected, "{:?}", t.problem());
        assert_eq!(t.problem(), None);
        assert!(world.lock().unwrap().opens >= 2);
        assert!(gradients(&world).len() > sends);
        assert_eq!(gradients(&world).last(), Some(&6.0));
    }

    fn powers(world: &Arc<Mutex<World>>) -> Vec<i16> {
        let written = &world.lock().unwrap().written;
        let power = |b: &Vec<u8>| match ControlCommand::decode(b) {
            Ok(ControlCommand::SetTargetPower(w)) => Some(w),
            _ => None,
        };
        written.iter().filter_map(power).collect()
    }

    #[tokio::test(start_paused = true)]
    async fn holds_a_power_again_after_a_drop_out_then_goes_back_to_hills() {
        let (mut t, bike, world) = rig();
        t.connect().await.unwrap();
        t.want(Want::Power(250.0));
        after(5.0).await;
        assert!((t.latest().power_w - 250.0).abs() < 15.0);
        assert_eq!(powers(&world), [250]);
        bike.lock().unwrap().apply_fault(Fault::Disconnect);
        after(25.0).await;
        assert_eq!(powers(&world), [250, 250]);
        // No more than the machine says it can do.
        t.want(Want::Power(900.0));
        after(1.0).await;
        assert_eq!(powers(&world).last(), Some(&600));

        t.want(grade(3.0));
        after(5.0).await;
        assert_eq!(gradients(&world).last(), Some(&3.0));
        assert!((t.latest().power_w - 200.0).abs() < 15.0);
        t.want(Want::Power(250.0));
        after(1.0).await;
        t.disconnect().await.unwrap();
        let last = world.lock().unwrap().written.last().cloned().unwrap();
        assert_eq!(last, Want::from(grade(0.0)).command().encode().unwrap());
    }

    #[tokio::test(start_paused = true)]
    async fn says_when_it_cannot_hold_a_power() {
        let (mut t, _bike, world) = rig();
        world.lock().unwrap().no_erg = true;
        t.connect().await.unwrap();
        assert!(!t.no_erg());
        t.want(Want::Power(250.0));
        after(1.0).await;
        assert!(t.no_erg());
        assert_eq!((powers(&world).len(), t.problem()), (1, None));
        t.want(grade(3.0));
        after(1.0).await;
        assert_eq!(gradients(&world).last(), Some(&3.0));
    }

    #[tokio::test(start_paused = true)]
    async fn slow_replies_keep_one_command_out_and_send_only_the_latest() {
        let (mut t, bike, world) = rig();
        t.connect().await.unwrap();
        after(1.0).await;
        bike.lock().unwrap().apply_fault(Fault::DelayReplies2s);
        let before = gradients(&world).len();
        for pct in [1.0, 2.0, 3.0, 4.0, 5.0] {
            t.want(grade(pct));
            after(0.2).await;
        }
        after(3.0).await;
        assert_eq!(gradients(&world)[before..], [1.0, 5.0]);
    }

    #[tokio::test(start_paused = true)]
    async fn spikes_and_garbage_are_ignored() {
        let (mut t, bike, _world) = rig();
        t.connect().await.unwrap();
        after(3.0).await;
        for fault in [Fault::PowerSpike2500, Fault::Malformed] {
            bike.lock().unwrap().apply_fault(fault);
            after(0.15).await;
            assert!((t.latest().power_w - 200.0).abs() < 15.0, "{fault:?}");
            assert!(t.latest().connected);
        }
    }

    #[test]
    fn power_holds_a_second_then_fades_over_two() {
        assert_eq!(faded_power(200.0, 0.9), 200.0);
        assert_eq!(faded_power(200.0, 2.0), 100.0);
        assert_eq!(faded_power(200.0, 3.5), 0.0);
    }
}
