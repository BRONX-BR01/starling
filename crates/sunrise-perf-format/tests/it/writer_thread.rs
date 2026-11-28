use std::io::{self, Read, Write};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use flate2::read::GzDecoder;
use prost::Message;
use sunrise_perf_format::v1::{
    Capture, HealthSample, SampleProfile, Side, Stop, StringEntry, Warning, WarningCode,
};
use sunrise_perf_format::{Field, PartMerger, WriterThread};

/// A file that blocks every write until the test opens it, standing in for a stalled disk.
#[derive(Clone, Default)]
struct StalledDisk {
    open: Arc<(Mutex<bool>, Condvar)>,
    bytes: Arc<Mutex<Vec<u8>>>,
}

impl StalledDisk {
    fn release(&self) {
        *self.open.0.lock().unwrap() = true;
        self.open.1.notify_all();
    }
}

impl Write for StalledDisk {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let (lock, cvar) = &*self.open;
        drop(
            cvar.wait_while(lock.lock().unwrap(), |open| !*open)
                .unwrap(),
        );
        self.bytes.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn health(side: Side, t: f64) -> Field {
    Field::Health(HealthSample {
        side: side as i32,
        t,
        ..Default::default()
    })
}

#[test]
fn a_full_channel_drops_and_counts_without_waiting_and_stop_records_the_drops() {
    let disk = StalledDisk::default();
    let writer = WriterThread::spawn(disk.clone()).unwrap();
    let tx = writer.sender();

    for i in 0..4096 {
        assert!(
            tx.send(health(Side::Server, i as f64)),
            "message {i} fits the 4,096-message channel"
        );
    }
    let started = Instant::now();
    let refused = (0..100)
        .filter(|&i| !tx.send(health(Side::Server, i as f64)))
        .count()
        + (0..5)
            .filter(|&i| !tx.send(health(Side::Client, i as f64)))
            .count();
    let took = started.elapsed();
    assert_eq!(refused, 105, "every send past a full channel is refused");
    assert!(
        took < Duration::from_millis(500),
        "105 refused sends took {took:?}: they waited on the writer"
    );
    assert_eq!(
        (tx.dropped(Side::Server), tx.dropped(Side::Client)),
        (100, 5)
    );

    disk.release();
    assert!(tx.send(Field::Stop(Stop {
        side: Side::Server as i32,
        t: 9.0,
        ..Default::default()
    })));
    assert!(tx.send(Field::Stop(Stop {
        side: Side::Client as i32,
        t: 9.0,
        ..Default::default()
    })));
    drop(tx);
    writer.finish().unwrap();

    let mut inflated = Vec::new();
    GzDecoder::new(&disk.bytes.lock().unwrap()[..])
        .read_to_end(&mut inflated)
        .unwrap();
    let capture = Capture::decode(&inflated[..]).unwrap();
    assert_eq!(capture.format, 1);
    assert_eq!(capture.health.len(), 4096);
    assert!(
        capture
            .health
            .iter()
            .enumerate()
            .all(|(i, h)| h.t == i as f64),
        "queued fields keep their order"
    );
    let drops: Vec<_> = capture
        .stop
        .iter()
        .map(|s| (s.side(), s.overhead.unwrap_or_default().dropped_messages))
        .collect();
    assert_eq!(drops, [(Side::Server, 100), (Side::Client, 5)]);
}

#[test]
fn final_samples_and_deferred_strings_survive_a_full_writer_channel() {
    let disk = StalledDisk::default();
    let writer = WriterThread::spawn(disk.clone()).unwrap();
    let tx = writer.sender();
    for i in 0..4096 {
        assert!(tx.send(health(Side::Client, i as f64)));
    }
    let entry = StringEntry {
        side: Side::Client as i32,
        id: 1,
        text: "sampled function".into(),
    };
    let deferred = tx.try_send_string(entry.clone()).unwrap_err();

    let (result, completion) = std::sync::mpsc::channel();
    let sender = std::thread::spawn(move || {
        let sent = tx.send_required(Field::String(deferred)).and_then(|()| {
            tx.send_required(Field::Samples(SampleProfile {
                side: Side::Client as i32,
                ..Default::default()
            }))
        });
        let _ = result.send(sent);
    });
    let early = completion.recv_timeout(Duration::from_millis(30));
    disk.release();
    sender.join().unwrap();
    assert!(matches!(
        early,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout)
    ));
    completion.recv().unwrap().unwrap();
    let (_, samples_missing) = writer.finish_with_sample_status().unwrap();
    assert!(!samples_missing);

    let mut inflated = Vec::new();
    GzDecoder::new(&disk.bytes.lock().unwrap()[..])
        .read_to_end(&mut inflated)
        .unwrap();
    let capture = Capture::decode(&inflated[..]).unwrap();
    assert_eq!(capture.strings, [entry]);
    assert_eq!(capture.samples.len(), 1);
    assert_eq!(capture.samples[0].side(), Side::Client);
}

#[test]
fn a_missing_sample_table_is_reported_for_local_and_transferred_captures() {
    let writer = WriterThread::spawn(Vec::new()).unwrap();
    writer
        .sender()
        .send_required(Field::Warning(Warning {
            side: Side::Server as i32,
            code: WarningCode::SampleTableUnavailable as i32,
            ..Default::default()
        }))
        .unwrap();
    let (bytes, samples_missing) = writer.finish_with_sample_status().unwrap();
    assert!(samples_missing);

    let mut transferred = PartMerger::new();
    transferred.push(&bytes[..]).unwrap();
    transferred.finish().unwrap();
    assert!(transferred.samples_missing());
}
