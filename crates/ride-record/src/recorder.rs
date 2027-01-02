//! Writes the log from its own thread. Each sample is on disk before the next
//! is due, so a crash costs about a second of riding.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use crate::RecordError;
use crate::log::{Note, RideLog, Sample};

enum Msg {
    Sample(Sample),
    Note(Note),
    RouteM(f64),
    Finish,
}

/// A ride being recorded. Dropping it without [`Recorder::finish`] leaves the
/// ride unfinished, as a crash would.
#[derive(Debug)]
pub struct Recorder {
    tx: Sender<Msg>,
    thread: JoinHandle<Result<Option<PathBuf>, RecordError>>,
    problem: Arc<Mutex<Option<String>>>,
}

impl Recorder {
    pub fn start(log: RideLog) -> Self {
        let (tx, rx) = mpsc::channel();
        let problem = Arc::new(Mutex::new(None));
        let report = problem.clone();
        let thread = std::thread::spawn(move || run(log, &rx, &report));
        Self {
            tx,
            thread,
            problem,
        }
    }

    pub fn push(&self, sample: Sample) {
        self.send(Msg::Sample(sample));
    }

    pub fn note(&self, note: Note) {
        self.send(Msg::Note(note));
    }

    /// How much of the GPX route has been ridden.
    pub fn route_m(&self, gone_m: f64) {
        self.send(Msg::RouteM(gone_m));
    }

    fn send(&self, msg: Msg) {
        if self.tx.send(msg).is_err() {
            *self.problem.lock().unwrap() = Some(RecordError::Stopped.to_string());
        }
    }

    /// Why the ride is not being saved, if it is not.
    pub fn problem(&self) -> Option<String> {
        self.problem.lock().unwrap().clone()
    }

    /// Write out what is left and mark the ride complete.
    pub fn finish(self) -> Result<PathBuf, RecordError> {
        let _ = self.tx.send(Msg::Finish);
        match self.thread.join() {
            Ok(path) => path?.ok_or(RecordError::Stopped),
            Err(_) => Err(RecordError::Stopped),
        }
    }
}

fn run(
    mut log: RideLog,
    rx: &Receiver<Msg>,
    problem: &Mutex<Option<String>>,
) -> Result<Option<PathBuf>, RecordError> {
    while let Ok(first) = rx.recv() {
        // Anything that queued up during the last sync shares the next one.
        let mut wrote = Ok(());
        for msg in std::iter::once(first).chain(rx.try_iter()) {
            match msg {
                Msg::Sample(s) => wrote = wrote.and(log.append(&s)),
                Msg::Note(n) => wrote = wrote.and(log.note(&n)),
                Msg::RouteM(m) => wrote = wrote.and(log.route_m(m)),
                Msg::Finish => return log.finish().map(Some),
            }
        }
        let wrote = wrote.and_then(|()| log.sync());
        *problem.lock().unwrap() = wrote.err().map(|e| e.to_string());
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::Ride;
    use crate::log::tests::{header, sample};
    use crate::rides::unfinished;

    #[test]
    fn records_and_finishes() {
        let dir = tempfile::tempdir().unwrap();
        let r = Recorder::start(RideLog::create(dir.path(), &header()).unwrap());
        (1..=50).for_each(|i| r.push(sample(i)));
        assert_eq!(r.problem(), None);
        let ride = Ride::read(&r.finish().unwrap()).unwrap();
        assert_eq!(ride.samples.len(), 50);
        assert!(ride.finished);
    }

    #[test]
    fn dropped_recorder_leaves_an_unfinished_ride_with_every_sample() {
        let dir = tempfile::tempdir().unwrap();
        let r = Recorder::start(RideLog::create(dir.path(), &header()).unwrap());
        (1..=5).for_each(|i| r.push(sample(i)));
        let Recorder { tx, thread, .. } = r;
        drop(tx);
        assert!(thread.join().unwrap().unwrap().is_none());
        let found = unfinished(dir.path());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].distance_m, Some(25.0));
    }
}
