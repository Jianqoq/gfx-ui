use super::*;

fn request() -> Request {
    Request {
        size: [320, 240],
        config: PresentationConfig::default(),
    }
}

#[test]
fn layout_can_progress_while_configuration_is_waiting() {
    let (started, observe) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let mut worker = Worker::spawn(move |request| {
        started.send(()).unwrap();
        wait.recv().unwrap();
        Ok(request.size)
    })
    .unwrap();
    worker.begin(request()).unwrap();
    observe.recv().unwrap();
    let overlapping = worker.begin(request());
    release.send(()).unwrap();
    drop(release);
    assert_eq!(worker.finish().unwrap().unwrap(), [320, 240]);
    assert!(overlapping.is_err(), "never overlap capability requests");
    assert!(worker.finish().unwrap().is_none());
}

#[test]
fn configuration_errors_and_panics_cross_the_join() {
    let mut failed: Worker<()> =
        Worker::spawn(|_| anyhow::bail!("injected configure error")).unwrap();
    failed.begin(request()).unwrap();
    assert!(
        failed
            .finish()
            .unwrap_err()
            .to_string()
            .contains("injected configure error")
    );
    let mut panicked: Worker<()> = Worker::spawn(|_| panic!("injected worker panic")).unwrap();
    panicked.begin(request()).unwrap();
    assert!(
        panicked
            .finish()
            .unwrap_err()
            .to_string()
            .contains("worker stopped")
    );
}

#[test]
fn dropping_a_pending_worker_joins_and_releases_its_result() {
    let owner = Arc::new(());
    let weak = Arc::downgrade(&owner);
    let mut worker = Worker::spawn(move |_| Ok(owner.clone())).unwrap();
    worker.begin(request()).unwrap();
    drop(worker);
    assert!(weak.upgrade().is_none());
}
