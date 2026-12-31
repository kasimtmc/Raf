//! The file operations' queue: operations run one after another on a thread of their own (`raf_ops::run`), the
//! screen reading how far the one running is a few times a second, answering what it asks (a name taken, an entry
//! that couldn't be read or written) and stopping it when the user cancels.

use raf_ops::{Answer, Conflict, Decision, ErrorAnswer, Failure, Job, Kind, Observer, Progress, Report};
use std::collections::VecDeque;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};

/// What the running operation asks the user.
#[derive(Clone, Debug, PartialEq)]
pub enum Question {
    Conflict(Conflict),
    /// An entry that couldn't be read or written, and the system's message.
    Error { path: PathBuf, message: String },
}

/// The user's answer to a [`Question`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reply {
    Conflict(Decision),
    Error(ErrorAnswer),
}

/// How an operation ended.
#[derive(Debug)]
pub enum Ended {
    Done(Report),
    Cancelled,
    /// A folder copied or moved into itself or a folder in it.
    IntoItself(PathBuf),
    /// An entry couldn't be read or written, and the user said to stop.
    Failed { path: PathBuf, message: String },
}

/// What the operation's thread and the screen share.
#[derive(Default)]
struct Shared {
    progress: Progress,
    question: Option<Question>,
    reply: Option<Reply>,
    cancel: bool,
    /// The operation's end, once it ended.
    end: Option<Ended>,
}

/// One operation running: what both sides hold.
#[derive(Clone, Default)]
pub struct Running {
    shared: Arc<(Mutex<Shared>, Condvar)>,
}

impl Running {
    fn with<T>(&self, f: impl FnOnce(&mut Shared) -> T) -> T {
        f(&mut self.shared.0.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// Starts `job` on a thread of its own.
    pub fn start(job: Job) -> Running {
        let running = Running::default();
        let worker = running.clone();
        std::thread::spawn(move || {
            let ran = if job.kind.compresses() {
                raf_archive::compress(&job, &worker)
            } else if job.kind == Kind::Extract {
                raf_archive::extract(&job, &worker)
            } else if crate::konrul::involves(&job) {
                crate::konrul::run_job(&job, &worker)
            } else {
                raf_ops::run(&job, &worker)
            };
            let end = match ran {
                Ok(report) => Ended::Done(report),
                Err(Failure::Cancelled) => Ended::Cancelled,
                Err(Failure::IntoItself(path)) => Ended::IntoItself(path),
                Err(Failure::Io { path, error }) => Ended::Failed { path, message: error.to_string() },
            };
            worker.with(|s| s.end = Some(end));
        });
        running
    }

    /// How far it is, what it asks, and its end once it ended (taken: told once).
    pub fn look(&self) -> (Progress, Option<Question>, Option<Ended>) {
        self.with(|s| (s.progress.clone(), s.question.clone(), s.end.take()))
    }

    /// Answers its question.
    pub fn reply(&self, reply: Reply) {
        self.with(|s| {
            s.question = None;
            s.reply = Some(reply);
        });
        self.shared.1.notify_all();
    }

    /// Stops it (between entries, or between a file's pieces); a question waiting is answered to stop.
    pub fn cancel(&self) {
        self.with(|s| s.cancel = true);
        self.shared.1.notify_all();
    }

    /// Asks the screen `question` and waits for the reply (none when cancelled).
    fn ask(&self, question: Question) -> Option<Reply> {
        let (lock, wake) = &*self.shared;
        let mut shared = lock.lock().unwrap_or_else(|e| e.into_inner());
        shared.question = Some(question);
        shared.reply = None;
        loop {
            if shared.cancel {
                shared.question = None;
                return None;
            }
            if let Some(reply) = shared.reply.take() {
                return Some(reply);
            }
            shared = wake.wait(shared).unwrap_or_else(|e| e.into_inner());
        }
    }
}

impl Observer for Running {
    fn progress(&self, progress: &Progress) {
        self.with(|s| s.progress = progress.clone());
    }

    fn conflict(&self, conflict: &Conflict) -> Decision {
        match self.ask(Question::Conflict(conflict.clone())) {
            Some(Reply::Conflict(decision)) => decision,
            _ => Decision { answer: Answer::Skip, for_all: true },
        }
    }

    fn error(&self, path: &Path, error: &io::Error) -> ErrorAnswer {
        match self.ask(Question::Error { path: path.to_path_buf(), message: error.to_string() }) {
            Some(Reply::Error(answer)) => answer,
            _ => ErrorAnswer::Abort,
        }
    }

    fn cancelled(&self) -> bool {
        self.with(|s| s.cancel)
    }
}

/// The operations waiting their turn, and the one running.
#[derive(Default)]
pub struct Queue {
    pub waiting: VecDeque<Job>,
    pub running: Option<(Job, Running)>,
}

impl Queue {
    /// The next operation started, if none is running; whether one was.
    pub fn start_next(&mut self) -> bool {
        if self.running.is_some() {
            return false;
        }
        match self.waiting.pop_front() {
            Some(job) => {
                let running = Running::start(job.clone());
                self.running = Some((job, running));
                true
            }
            None => false,
        }
    }
}

/// What the screen shows of the running operation.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub kind: Kind,
    pub progress: Progress,
    pub question: Option<Question>,
    /// How many wait after it.
    pub waiting: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn wait_for(running: &Running, until: impl Fn(&(Progress, Option<Question>, Option<Ended>)) -> bool) {
        let start = Instant::now();
        loop {
            let look = running.look();
            if until(&look) {
                // (an end taken is put back for the next look)
                if let Some(end) = look.2 {
                    running.with(|s| s.end = Some(end));
                }
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_question_waits_for_its_reply_and_cancelling_ends_it() {
        let dir = std::env::temp_dir().join(format!("raf-jobs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("to")).unwrap();
        std::fs::write(dir.join("a.txt"), "yeni").unwrap();
        std::fs::write(dir.join("to/a.txt"), "eski").unwrap();
        let job = || Job { kind: Kind::Copy, sources: vec![dir.join("a.txt")], target: dir.join("to") };

        let running = Running::start(job());
        wait_for(&running, |l| matches!(l.1, Some(Question::Conflict(_))));
        running.reply(Reply::Conflict(Decision { answer: Answer::KeepBoth, for_all: false }));
        wait_for(&running, |l| l.2.is_some());
        assert!(matches!(running.look().2, Some(Ended::Done(_))));
        assert_eq!(std::fs::read_to_string(dir.join("to/a (2).txt")).unwrap(), "yeni");

        let running = Running::start(job());
        wait_for(&running, |l| l.1.is_some());
        running.cancel();
        wait_for(&running, |l| l.2.is_some());
        assert!(matches!(running.look().2, Some(Ended::Cancelled)));
        assert_eq!(std::fs::read_to_string(dir.join("to/a.txt")).unwrap(), "eski");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_runs_at_a_time() {
        let mut queue = Queue::default();
        let job = Job { kind: Kind::Copy, sources: vec![], target: std::env::temp_dir() };
        queue.waiting.extend([job.clone(), job]);
        assert!(queue.start_next());
        assert!(!queue.start_next());
        assert_eq!(queue.waiting.len(), 1);
    }
}
