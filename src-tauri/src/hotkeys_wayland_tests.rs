use super::*;

fn configuration(trigger: &str) -> (Configuration, mpsc::Receiver<Result<(), String>>) {
    let (reply, result) = mpsc::channel();
    (
        Configuration {
            bindings: vec![Binding {
                action: "PlayPause".into(),
                description: "Play / Pause".into(),
                trigger: trigger.into(),
            }],
            replies: vec![reply],
            generation: 1,
            latest: Arc::new(AtomicU64::new(1)),
        },
        result,
    )
}

#[test]
fn identical_configs_coalesce_and_disable_cancels_pending_authorization() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let (mut original, first) = configuration("CTRL+space");
        let (duplicate, second) = configuration("CTRL+space");
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        tx.send(Command::Configure(duplicate)).unwrap();
        tx.send(Command::Configure(Configuration { bindings: vec![], replies: vec![], generation: 2, latest: original.latest.clone() })).unwrap();
        let result = wait_or_replace(std::future::pending::<Result<(), String>>(), &mut original, &mut rx).await;
        assert!(matches!(result, Outcome::Replaced(Some(Command::Configure(config))) if config.bindings.is_empty()));
        assert_eq!(first.recv().unwrap(), Ok(()));
        assert_eq!(second.recv().unwrap(), Ok(()));
    });
}

#[test]
fn out_of_order_configurations_cannot_restore_old_bindings() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let (mut current, current_result) = configuration("CTRL+space");
        current.generation = 3;
        current.latest.store(3, Ordering::Release);
        let (mut stale, stale_result) = configuration("ALT+space");
        stale.generation = 2;
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        tx.send(Command::Configure(stale)).unwrap();
        tx.send(Command::Configure(Configuration {
            bindings: vec![], replies: vec![], generation: 4, latest: current.latest.clone(),
        })).unwrap();
        let result = wait_or_replace(std::future::pending::<Result<(), String>>(), &mut current, &mut rx).await;
        assert!(matches!(result, Outcome::Replaced(Some(Command::Configure(config))) if config.generation == 4));
        assert_eq!(stale_result.recv().unwrap(), Ok(()));
        assert_eq!(current_result.recv().unwrap(), Ok(()));
    });
}

#[test]
fn late_permission_result_is_discarded_after_a_new_request() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let (mut current, result) = configuration("CTRL+space");
        current.latest.store(2, Ordering::Release);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let latest = current.latest.clone();
        tokio::spawn(async move {
            tokio::task::yield_now().await;
            let _ = tx.send(Command::Configure(Configuration { bindings: vec![], replies: vec![], generation: 2, latest }));
        });
        let outcome = wait_or_replace(std::future::ready(Ok("late permission grant")), &mut current, &mut rx).await;
        assert!(matches!(outcome, Outcome::Replaced(Some(Command::Configure(config))) if config.generation == 2));
        assert_eq!(result.recv().unwrap(), Ok(()));
    });
}
