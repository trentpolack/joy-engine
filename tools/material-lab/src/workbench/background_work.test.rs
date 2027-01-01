// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Unit tests for `src/workbench/background_work.rs`.

use super::*;
use std::time::{
    Duration,
    Instant,
};

const TIMEOUT: Duration = Duration::from_secs(30);

/// Builds to wait for cancellation in, or a preview.
struct Edit {
    value: u32,
    until_cancelled: bool,
}

impl Request for Edit {
    fn merge(self, newer: Self) -> Self {
        newer
    }
}

#[test]
fn a_restart_cancels_the_running_request_and_replaces_waiting_ones() {
    let worker = Worker::start("test", |edit: Edit, watch, reporter| {
        reporter.send((edit.value, "started"));
        while edit.until_cancelled && !watch.is_cancelled() {
            std::thread::sleep(Duration::from_millis(1));
        }
        reporter.send((edit.value, if watch.is_cancelled() { "cancelled" } else { "finished" }));
    });
    worker.restart(Edit {
        value: 1,
        until_cancelled: true,
    });
    assert_eq!(worker.updates.recv_timeout(TIMEOUT).unwrap(), (1, "started"));
    // Following doesn't cancel it; restarting does.
    worker.follow(Edit {
        value: 2,
        until_cancelled: false,
    });
    assert!(worker.updates.recv_timeout(Duration::from_millis(50)).is_err());
    worker.restart(Edit {
        value: 3,
        until_cancelled: false,
    });
    let next = || worker.updates.recv_timeout(TIMEOUT).unwrap();
    assert_eq!([next(), next(), next()], [(1, "cancelled"), (3, "started"), (3, "finished")]);
}

#[test]
fn a_job_that_dies_is_reported() {
    let job: Job<()> = Job::start("test", |_| panic!("the export failed (expected by this test)"));
    let deadline = Instant::now() + TIMEOUT;
    while job.poll().is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(job.poll(), Some(JobUpdate::Lost));
}
