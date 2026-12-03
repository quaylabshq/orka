use super::*;
use proptest::prelude::*;
use std::collections::HashSet;

const PROJECTS: [&str; 3] = [WORKSPACE, "a", "b"];

#[derive(Clone, Debug)]
enum Step {
    Request(usize, u8),
    Claim,
    Cancel(usize),
    Settle(u8),
    Crash,
    Wait(i64),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => (0..PROJECTS.len(), 0u8..3).prop_map(|(p, priority)| Step::Request(p, priority)),
        3 => Just(Step::Claim),
        2 => (1..PROJECTS.len()).prop_map(Step::Cancel),
        3 => (0u8..7).prop_map(Step::Settle),
        1 => Just(Step::Crash),
        1 => (1i64..3_600_000).prop_map(Step::Wait),
    ]
}

fn outcome(code: u8) -> Result<Outcome> {
    match code {
        0 => Ok(Outcome::Synced),
        1 => Ok(Outcome::Skipped),
        2 => Ok(Outcome::Deferred),
        3 => Ok(Outcome::Captured),
        4 => Ok(Outcome::Yielded),
        5 => Err("500: service unavailable".into()),
        _ => Err("409: item failed".into()),
    }
}

fn priority(code: u8) -> Priority {
    match code {
        0 => Priority::Timer,
        1 => Priority::Local,
        _ => Priority::User,
    }
}

fn queue_db() -> (tempfile::TempDir, Connection) {
    let root = tempfile::tempdir().unwrap();
    let db = db::open_at(root.path()).unwrap();
    for id in &PROJECTS[1..] {
        db.execute(
            "INSERT INTO projects VALUES(?,?)",
            params![id, json!({ "id": id }).to_string()],
        )
        .unwrap();
    }
    (root, db)
}

fn row(db: &Connection, project: &str) -> Option<i64> {
    db.query_row(
        "SELECT not_before FROM sync_queue WHERE project=?",
        [project],
        |r| r.get(0),
    )
    .optional()
    .unwrap()
}

/// What the user is owed, kept beside the real queue. A request is owed a run
/// until a job that started after it settles, and a Cancel withdraws every
/// request made before it.
#[derive(Default)]
struct Model {
    owed: HashSet<String>,
    withdrawn: HashSet<String>,
    running: Option<(Job, bool)>,
}

fn check(db: &Connection, model: &Model, now: i64) -> std::result::Result<(), TestCaseError> {
    let running = model.running.as_ref().map(|(job, _)| job.project.as_str());
    for project in PROJECTS {
        let not_before = row(db, project);
        // #189: a cancelled sync never starts again by itself.
        if model.withdrawn.contains(project) {
            prop_assert!(
                not_before.is_none() || not_before == Some(RUNNING),
                "{project} was cancelled but is queued to run at {not_before:?}"
            );
        }
        // #102 and #189: a request made after Cancel, or during a job, stays queued.
        if model.owed.contains(project) && running != Some(project) {
            prop_assert!(
                not_before.is_some_and(|at| at != RUNNING),
                "{project} has an outstanding request but its row is {not_before:?}"
            );
        }
        // A row parked as running needs a live claim, or nothing will ever
        // settle or recover it before the next launch.
        if not_before == Some(RUNNING) {
            prop_assert!(
                SyncQueue::running(db, project).unwrap(),
                "{project} is parked as running without a claim"
            );
        }
    }
    if let Some(job) = SyncQueue::next(db, now).unwrap() {
        prop_assert!(
            !model.withdrawn.contains(&job.project),
            "{} was cancelled but is next to run",
            job.project
        );
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// Requests, claims, Cancel, every settle outcome and a crash with
    /// recovery, in any order, against what the user is owed.
    #[test]
    fn a_cancelled_sync_stays_cancelled_and_later_requests_still_run(
        steps in proptest::collection::vec(step(), 1..40),
    ) {
        let (_root, db) = queue_db();
        let interval = Interval::from_config(&json!({"syncMinutes": 15}));
        let mut queue = SyncQueue::new(0);
        let mut model = Model::default();
        let mut now = 1_000;
        for step in steps {
            match step {
                Step::Request(p, level) => {
                    let project = PROJECTS[p];
                    SyncQueue::enqueue(&db, project, priority(level), "request", now).unwrap();
                    model.withdrawn.remove(project);
                    model.owed.insert(project.into());
                }
                Step::Claim => {
                    if model.running.is_none() {
                        if let Some(job) = SyncQueue::claim(&db, now).unwrap() {
                            let wanted = model.owed.remove(&job.project);
                            model.running = Some((job, wanted));
                        }
                    }
                }
                Step::Cancel(p) => {
                    let project = PROJECTS[p];
                    SyncQueue::cancel(&db, project).unwrap();
                    model.owed.remove(project);
                    model.withdrawn.insert(project.into());
                    if let Some((job, wanted)) = model.running.as_mut() {
                        if job.project == project {
                            *wanted = false;
                        }
                    }
                }
                Step::Settle(code) => {
                    if let Some((job, wanted)) = model.running.take() {
                        let project = job.project.clone();
                        let result = outcome(code);
                        let retries = matches!(
                            result,
                            Ok(Outcome::Deferred | Outcome::Yielded) | Err(_)
                        );
                        queue.settle(&db, job, &result, now, &interval).unwrap();
                        if retries && wanted {
                            model.owed.insert(project);
                        }
                    }
                }
                Step::Crash => {
                    if let Some((job, wanted)) = model.running.take() {
                        if wanted {
                            model.owed.insert(job.project);
                        }
                    }
                    SyncQueue::recover(&db, now).unwrap();
                }
                Step::Wait(ms) => now += ms,
            }
            check(&db, &model, now)?;
        }
    }
}
