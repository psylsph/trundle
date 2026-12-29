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
const SILENT_LIMIT: u32 = 4;
/// Between attempts to find the strap, leaving the radio to the trainer.
const RETRY: Duration = Duration::from_secs(10);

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
    stop: oneshot::Sender<()>,
    task: tokio::task::JoinHandle<()>,
}

impl HeartMonitor {
    pub fn start(link: impl HeartLink) -> Self {
        let (tx, status) = watch::channel(HeartStatus::default());
        let (stop, stopped) = oneshot::channel();
        Self {
            status,
            stop,
            task: tokio::spawn(run(link, tx, stopped)),
        }
    }

    pub fn latest(&self) -> HeartStatus {
        self.status.borrow().clone()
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
    mut stopped: oneshot::Receiver<()>,
) {
    loop {
        let stopping = tokio::select! {
            () = one_connection(&mut link, &tx) => false,
            _ = &mut stopped => true,
        };
        link.close().await;
        tx.send_modify(|s| {
            s.connected = false;
            s.bpm = None;
        });
        if stopping {
            return;
        }
        tokio::select! {
            () = sleep(RETRY) => {}
            _ = &mut stopped => return,
        }
    }
}

/// Connect and read until the strap goes away.
async fn one_connection(link: &mut impl HeartLink, tx: &watch::Sender<HeartStatus>) {
    let (name, mut readings) = match link.open().await {
        Ok(open) => open,
        Err(e) => {
            info!("no heart rate monitor yet: {e}");
            return;
        }
    };
    tx.send_modify(|s| {
        s.connected = true;
        s.name = Some(name);
    });
    let mut silent = 0;
    while silent < SILENT_LIMIT {
        let bpm = match timeout(STALE, readings.recv()).await {
            Ok(Some(bytes)) => {
                silent = 0;
                decode_heart_rate(&bytes)
            }
            Ok(None) => return,
            Err(_) => {
                silent += 1;
                None
            }
        };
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
        let (m, _) = monitor([None, Some(first), Some(second)].into());
        sleep(MOMENT).await;
        assert_eq!(m.latest(), HeartStatus::default());

        sleep(RETRY).await;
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
        sleep(RETRY).await;
        b.send(vec![0, 150]).await.unwrap();
        sleep(MOMENT).await;
        assert_eq!(m.latest().bpm, Some(150));
    }

    #[tokio::test(start_paused = true)]
    async fn a_silent_strap_is_reconnected() {
        let (_quiet, first) = mpsc::channel(8);
        let (b, second) = mpsc::channel(8);
        let (m, _) = monitor([Some(first), Some(second)].into());
        sleep(STALE * SILENT_LIMIT + RETRY + MOMENT).await;
        b.send(vec![0, 99]).await.unwrap();
        sleep(MOMENT).await;
        assert_eq!(m.latest().bpm, Some(99));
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
