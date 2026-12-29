//! Heart rate from a Bluetooth strap or watch (Heart Rate service, 0x180D).
//!
//! [`HeartMonitor`] looks for the strap, reads it and reconnects from its own
//! task, so a missing strap never holds up a ride. It works over a
//! [`HeartLink`]; the radio one is in `ble`.

use std::time::Duration;

use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::{sleep, timeout};
use tracing::info;

use crate::TrainerError;

/// A reading older than this is no longer shown or recorded.
const STALE: Duration = Duration::from_secs(5);
/// Silent for this many `STALE`s: the link is dead, whatever the radio says.
const SILENT_LIMIT: u32 = 2;
/// Wait before looking for a lost strap again. Doubles each time it is not
/// there, to leave the radio to the trainer.
const RETRY_FIRST: Duration = Duration::from_secs(1);
const RETRY_MAX: Duration = Duration::from_secs(10);

/// Heart rate from a Heart Rate Measurement (0x2A37). `None` if the strap
/// says it is off the skin, or the value or frame makes no sense.
pub fn decode_heart_rate(bytes: &[u8]) -> Option<u8> {
    let flags = *bytes.first()?;
    // Bits 1–2: contact is supported (bit 2) but not detected (bit 1).
    if flags & 0b110 == 0b100 {
        return None;
    }
    let bpm = if flags & 1 == 0 {
        u16::from(*bytes.get(1)?)
    } else {
        u16::from_le_bytes([*bytes.get(1)?, *bytes.get(2)?])
    };
    // 255 means "no value" in FIT and in the ride log's terms.
    u8::try_from(bpm).ok().filter(|b| (1..255).contains(b))
}

/// The radio side: find a strap and pass on its raw measurements.
pub trait HeartLink: Send + 'static {
    /// Connect; gives the strap's name and its measurements. The channel
    /// closes when the strap goes away. May be dropped part way, after which
    /// `close` is called.
    fn open(
        &mut self,
    ) -> impl Future<Output = Result<(String, mpsc::Receiver<Vec<u8>>), TrainerError>> + Send;
    fn close(&mut self) -> impl Future<Output = ()> + Send;
}

/// What the ride screen shows.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct HeartStatus {
    pub bpm: Option<u8>,
    pub connected: bool,
    /// The strap's name, once one has been found.
    pub name: Option<String>,
}

/// A strap being looked for or read. Dropping it also lets go of the strap.
#[derive(Debug)]
pub struct HeartMonitor {
    status: watch::Receiver<HeartStatus>,
    events: mpsc::UnboundedReceiver<String>,
    stop: oneshot::Sender<()>,
    task: tokio::task::JoinHandle<()>,
}

impl HeartMonitor {
    pub fn start(link: impl HeartLink) -> Self {
        let (tx, status) = watch::channel(HeartStatus::default());
        let (events_tx, events) = mpsc::unbounded_channel();
        let (stop, stopped) = oneshot::channel();
        Self {
            status,
            events,
            stop,
            task: tokio::spawn(run(link, tx, events_tx, stopped)),
        }
    }

    pub fn latest(&self) -> HeartStatus {
        self.status.borrow().clone()
    }

    /// The next thing that happened to the strap, in words, if any.
    pub fn next_event(&mut self) -> Option<String> {
        self.events.try_recv().ok()
    }

    /// Disconnect, giving up if the radio does not answer.
    pub async fn stop(self) {
        let _ = self.stop.send(());
        let _ = timeout(Duration::from_secs(3), self.task).await;
    }
}

async fn run(
    mut link: impl HeartLink,
    tx: watch::Sender<HeartStatus>,
    events: mpsc::UnboundedSender<String>,
    mut stopped: oneshot::Receiver<()>,
) {
    let mut retry = RETRY_FIRST;
    loop {
        let worked = tokio::select! {
            worked = one_connection(&mut link, &tx, &events) => Some(worked),
            _ = &mut stopped => None,
        };
        link.close().await;
        tx.send_modify(|s| {
            s.connected = false;
            s.bpm = None;
        });
        let Some(worked) = worked else {
            return;
        };
        if worked {
            retry = RETRY_FIRST;
        }
        tokio::select! {
            () = sleep(retry) => {}
            _ = &mut stopped => return,
        }
        retry = (retry * 2).min(RETRY_MAX);
    }
}

/// Connect and read until the strap goes away. True if it gave any reading.
async fn one_connection(
    link: &mut impl HeartLink,
    tx: &watch::Sender<HeartStatus>,
    events: &mpsc::UnboundedSender<String>,
) -> bool {
    let note = |text: String| {
        info!("heart rate: {text}");
        let _ = events.send(text);
    };
    let (name, mut readings) = match link.open().await {
        Ok(open) => open,
        Err(TrainerError::NoDevice) => {
            note("no strap found".into());
            return false;
        }
        Err(e) => {
            note(format!("could not connect: {e}"));
            return false;
        }
    };
    note(format!("connected to {name}"));
    tx.send_modify(|s| {
        s.connected = true;
        s.name = Some(name);
    });
    let (mut silent, mut worked, mut reading) = (0, false, false);
    loop {
        let (bpm, why) = match timeout(STALE, readings.recv()).await {
            Ok(Some(bytes)) => {
                silent = 0;
                let why = format!("strap sent no usable reading: {bytes:02X?}");
                (decode_heart_rate(&bytes), why)
            }
            Ok(None) => {
                note("connection lost".into());
                return worked;
            }
            Err(_) => {
                silent += 1;
                (None, "connected, but the strap went quiet".into())
            }
        };
        if silent >= SILENT_LIMIT {
            note("still quiet: reconnecting".into());
            return worked;
        }
        // Only changes are worth a line.
        if bpm.is_some() && !reading {
            note("readings arriving".into());
        } else if bpm.is_none() && (reading || !worked && silent == 1) {
            note(why);
        }
        reading = bpm.is_some();
        worked |= reading;
        tx.send_modify(|s| s.bpm = bpm);
    }
}

/// A made-up heart for the simulated bike: drifts towards a rate set by power.
#[derive(Debug, Clone)]
pub struct SimHeart {
    bpm: f64,
}

impl Default for SimHeart {
    fn default() -> Self {
        Self { bpm: 70.0 }
    }
}

impl SimHeart {
    pub fn step(&mut self, dt: f64, power_w: f64) -> HeartStatus {
        let target = (70.0 + 0.4 * power_w).min(190.0);
        self.bpm += (target - self.bpm) * (1.0 - (-dt / 30.0).exp());
        HeartStatus {
            bpm: Some(self.bpm.round() as u8),
            connected: true,
            name: Some("simulated heart".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    #[test]
    fn decodes_both_widths_and_ignores_extra_fields() {
        assert_eq!(decode_heart_rate(&[0x00, 142]), Some(142));
        assert_eq!(decode_heart_rate(&[0x01, 142, 0]), Some(142));
        // Contact detected, energy expended and an RR interval follow.
        assert_eq!(decode_heart_rate(&[0x1E, 88, 1, 0, 0x20, 3]), Some(88));
    }

    #[test]
    fn no_contact_zero_and_broken_frames_are_no_reading() {
        for bytes in [
            &[0x04, 142][..], // contact supported, not detected
            &[0x00, 0],
            &[0x01, 0x2C, 0x01], // 300
            &[0x01, 142],
            &[0x00],
            &[],
        ] {
            assert_eq!(decode_heart_rate(bytes), None, "{bytes:?}");
        }
    }

    type Opens = VecDeque<Option<mpsc::Receiver<Vec<u8>>>>;

    /// Hands out one prepared connection per `open`; `None` is "not found".
    /// With nothing left it searches for ever.
    struct Fake {
        opens: Opens,
        closes: Arc<Mutex<u32>>,
    }

    impl HeartLink for Fake {
        async fn open(&mut self) -> Result<(String, mpsc::Receiver<Vec<u8>>), TrainerError> {
            match self.opens.pop_front() {
                Some(Some(rx)) => Ok(("strap".into(), rx)),
                Some(None) => Err(TrainerError::NoDevice),
                None => std::future::pending().await,
            }
        }

        async fn close(&mut self) {
            *self.closes.lock().unwrap() += 1;
        }
    }

    fn monitor(opens: Opens) -> (HeartMonitor, Arc<Mutex<u32>>) {
        let closes = Arc::default();
        let link = Fake {
            opens,
            closes: Arc::clone(&closes),
        };
        (HeartMonitor::start(link), closes)
    }

    const MOMENT: Duration = Duration::from_millis(10);

    #[tokio::test(start_paused = true)]
    async fn reads_reconnects_and_never_shows_an_old_reading() {
        let (a, first) = mpsc::channel(8);
        let (b, second) = mpsc::channel(8);
        let (mut m, _) = monitor([None, Some(first), Some(second)].into());
        sleep(MOMENT).await;
        assert_eq!(m.latest(), HeartStatus::default());

        sleep(RETRY_FIRST).await;
        a.send(vec![0, 140]).await.unwrap();
        sleep(MOMENT).await;
        assert_eq!(m.latest().bpm, Some(140));
        assert_eq!(m.latest().name.as_deref(), Some("strap"));

        sleep(STALE + MOMENT).await;
        assert!(m.latest().connected);
        assert_eq!(m.latest().bpm, None);

        drop(a);
        sleep(MOMENT).await;
        assert!(!m.latest().connected);
        sleep(RETRY_FIRST).await;
        b.send(vec![0, 150]).await.unwrap();
        sleep(MOMENT).await;
        assert_eq!(m.latest().bpm, Some(150));
        b.send(vec![4, 150]).await.unwrap();
        sleep(MOMENT).await;
        let events: Vec<_> = std::iter::from_fn(|| m.next_event()).collect();
        assert_eq!(
            events,
            [
                "no strap found",
                "connected to strap",
                "readings arriving",
                "connected, but the strap went quiet",
                "connection lost",
                "connected to strap",
                "readings arriving",
                "strap sent no usable reading: [04, 96]",
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_silent_strap_is_reconnected() {
        let (_quiet, first) = mpsc::channel(8);
        let (b, second) = mpsc::channel(8);
        let (m, _) = monitor([Some(first), Some(second)].into());
        sleep(STALE * SILENT_LIMIT + RETRY_FIRST + MOMENT).await;
        b.send(vec![0, 99]).await.unwrap();
        sleep(MOMENT).await;
        assert_eq!(m.latest().bpm, Some(99));
    }

    #[tokio::test(start_paused = true)]
    async fn a_missing_strap_is_looked_for_less_and_less_often() {
        let (mut m, closes) = monitor((0..10).map(|_| None).collect());
        // Tries at 0, 1, 3, 7, 15, 25, 35 s.
        sleep(Duration::from_secs(36)).await;
        assert_eq!(*closes.lock().unwrap(), 7);
        assert_eq!(std::iter::from_fn(|| m.next_event()).count(), 7);
    }

    #[tokio::test(start_paused = true)]
    async fn stopping_lets_go_even_in_the_middle_of_a_search() {
        let (m, closes) = monitor(Opens::new());
        sleep(MOMENT).await;
        m.stop().await;
        assert_eq!(*closes.lock().unwrap(), 1);
    }

    #[test]
    fn simulated_heart_rises_with_effort() {
        let mut h = SimHeart::default();
        assert_eq!(h.step(0.05, 200.0).bpm, Some(70));
        (0..6000).for_each(|_| drop(h.step(0.05, 200.0)));
        assert_eq!(h.step(0.05, 200.0).bpm, Some(150));
    }
}
