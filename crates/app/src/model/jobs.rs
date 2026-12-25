//! What the background sync is doing, for the panel at the foot of the
//! sidebar. It follows `jobs.js` in the Electron app.
//!
//! Every method that depends on the time takes it, in milliseconds, so the
//! rules can be checked without a clock.

use bb_core::history::sync::{Job, JobState};

/// Jobs worth a row of their own. The rest are counted, not listed.
pub const MAX_ROWS: usize = 6;

/// How long a job that only tops a chat up has to last before it gets a
/// row. Opening a chat queues a sync of it; listed at once, a chat that is
/// already up to date would flash a row for a moment.
pub const MIN_VISIBLE_MS: u64 = 700;

/// How long after the last visible work the list folds by itself.
pub const COLLAPSE_MS: u64 = 4000;

/// Finished jobs kept, at most.
pub const RECENT_JOBS: usize = 50;

pub const COLLAPSE_TIP: &str = "Hide what is syncing";
pub const EXPAND_TIP: &str = "Show what is syncing";

/// One row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub chat_id: String,
    pub detail: String,
    /// Finished, well or badly: no progress bar.
    pub done: bool,
    pub failed: bool,
    /// Waiting its turn: nothing is being fetched for it yet.
    pub queued: bool,
}

/// What the panel shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    /// Work is going on that is worth showing.
    pub busy: bool,
    pub summary: String,
    /// The list is open. It is only ever open while busy.
    pub showing: bool,
    pub rows: Vec<Row>,
    /// How many more there are than rows.
    pub more: usize,
}

fn plural(count: u64, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

fn finished(job: &Job) -> bool {
    matches!(job.state, JobState::Done | JobState::Failed)
}

/// The line beside a chat's name.
pub fn detail(job: &Job) -> String {
    match job.state {
        JobState::Failed => {
            return job
                .error
                .clone()
                .filter(|error| !error.is_empty())
                .unwrap_or_else(|| "failed".to_owned());
        }
        JobState::Queued => return "Queued".to_owned(),
        _ => {}
    }
    let counts: Vec<String> = [
        (job.pages > 0).then(|| plural(u64::from(job.pages), "page", "pages")),
        (job.fetched > 0).then(|| plural(job.fetched, "message", "messages")),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !counts.is_empty() {
        return counts.join(" \u{b7} ");
    }
    match job.state {
        JobState::Started => "Starting",
        JobState::Backfilling => "Fetching older messages",
        JobState::Done => "Up to date",
        JobState::Queued | JobState::Failed => "",
    }
    .to_owned()
}

#[derive(Clone, Debug)]
pub struct Panel {
    /// Each job with when it was first heard of, in the order they came.
    jobs: Vec<(Job, u64)>,
    /// How many messages are stored, once that has been read.
    messages: Option<u64>,
    expanded: bool,
    /// What the user asked for. Once they have, the panel stops folding
    /// and unfolding by itself.
    user_expanded: Option<bool>,
    /// When visible work was last seen to have ended.
    idle_since: Option<u64>,
}

impl Default for Panel {
    fn default() -> Self {
        Self::new()
    }
}

impl Panel {
    pub fn new() -> Self {
        Panel {
            jobs: Vec::new(),
            messages: None,
            expanded: true,
            user_expanded: None,
            idle_since: None,
        }
    }

    /// A job changed, or is heard of for the first time.
    pub fn ingest(&mut self, job: Job, now: u64) {
        match self
            .jobs
            .iter_mut()
            .find(|(known, _)| known.chat_id == job.chat_id)
        {
            // Heard of again: it keeps its place. Its clock starts again
            // when it had finished and is at work once more, so a later
            // top-up has to last as long as the first to get a row. The
            // Electron app keeps the first clock, and then shows a row
            // for every chat that is opened a second time.
            Some((known, seen)) => {
                if finished(known) && !finished(&job) {
                    *seen = now;
                }
                *known = job;
            }
            None => self.jobs.push((job, now)),
        }
        // Finished jobs are let go, the oldest first. Work in hand stays.
        while self.jobs.len() > RECENT_JOBS {
            let oldest = self
                .jobs
                .iter()
                .enumerate()
                .filter(|(_, (job, _))| finished(job))
                .min_by_key(|(_, (job, _))| job.updated_at)
                .map(|(at, _)| at);
            match oldest {
                Some(at) => {
                    self.jobs.remove(at);
                }
                None => break,
            }
        }
        self.tick(now);
    }

    /// Whether a job has earned a row: it walks the chat, it failed, or it
    /// has lasted long enough.
    fn worth(job: &Job, seen: u64, now: u64) -> bool {
        job.walked || job.state == JobState::Failed || now.saturating_sub(seen) >= MIN_VISIBLE_MS
    }

    fn visible_active(&self, now: u64) -> Vec<&Job> {
        self.jobs
            .iter()
            .filter(|(job, seen)| !finished(job) && Self::worth(job, *seen, now))
            .map(|(job, _)| job)
            .collect()
    }

    /// A job from a reading of all jobs. One the panel has heard newer
    /// news of is left as it is.
    pub fn ingest_snapshot(&mut self, job: Job, now: u64) {
        let newer = self
            .jobs
            .iter()
            .any(|(known, _)| known.chat_id == job.chat_id && known.updated_at > job.updated_at);
        if !newer {
            self.ingest(job, now);
        }
    }

    /// Whether any job is unfinished, shown or not.
    pub fn working(&self) -> bool {
        self.jobs.iter().any(|(job, _)| !finished(job))
    }

    pub fn set_messages(&mut self, messages: u64) {
        self.messages = Some(messages);
    }

    /// Whether a chat is being synced or waits to be.
    pub fn syncing(&self, chat_id: &str) -> bool {
        self.jobs
            .iter()
            .any(|(job, _)| job.chat_id == chat_id && !finished(job))
    }

    /// The caret: fold or unfold the list, and stop doing it unasked.
    pub fn toggle(&mut self, now: u64) {
        self.expanded = !self.expanded;
        self.user_expanded = Some(self.expanded);
        self.idle_since = (!self.expanded).then_some(now);
    }

    /// Lets time pass: folds the list when nothing worth showing has
    /// happened for a while, unless the user has had their say.
    pub fn tick(&mut self, now: u64) {
        if self.user_expanded.is_some() {
            return;
        }
        if !self.visible_active(now).is_empty() {
            self.idle_since = None;
            self.expanded = true;
            return;
        }
        match self.idle_since {
            None => self.idle_since = Some(now),
            Some(since) if now.saturating_sub(since) >= COLLAPSE_MS => self.expanded = false,
            Some(_) => {}
        }
    }

    /// In how many milliseconds something changes by time alone: a job
    /// becomes worth a row, or the list folds. Nothing when neither.
    pub fn next_change(&self, now: u64) -> Option<u64> {
        // A job that is neither finished nor shown yet shows when it has
        // lasted long enough.
        let reveal = self
            .jobs
            .iter()
            .filter(|(job, seen)| !finished(job) && !Self::worth(job, *seen, now))
            .map(|(_, seen)| MIN_VISIBLE_MS.saturating_sub(now.saturating_sub(*seen)) + 5)
            .min();
        let fold = match self.idle_since {
            Some(since)
                if self.user_expanded.is_none()
                    && self.expanded
                    && self.visible_active(now).is_empty() =>
            {
                Some(COLLAPSE_MS.saturating_sub(now.saturating_sub(since)).max(1))
            }
            _ => None,
        };
        [reveal, fold].into_iter().flatten().min()
    }

    pub fn view(&self, now: u64) -> View {
        let active = self.visible_active(now);
        let mut done: Vec<&Job> = self
            .jobs
            .iter()
            .filter(|(job, seen)| finished(job) && Self::worth(job, *seen, now))
            .map(|(job, _)| job)
            .collect();
        done.sort_by_key(|job| std::cmp::Reverse(job.updated_at));
        let failed: Vec<&Job> = done
            .iter()
            .copied()
            .filter(|job| job.state == JobState::Failed)
            .collect();

        let summary = if !active.is_empty() {
            let running = active
                .iter()
                .filter(|job| job.state != JobState::Queued)
                .count();
            if running == 0 {
                format!(
                    "Waiting on {}",
                    plural(active.len() as u64, "chat", "chats")
                )
            } else if active.len() > running {
                format!("Syncing {running} of {}", active.len())
            } else {
                format!("Syncing {running}")
            }
        } else if !failed.is_empty() {
            format!(
                "{} could not be synced",
                plural(failed.len() as u64, "chat", "chats")
            )
        } else if let Some(messages) = self.messages {
            format!("Synced \u{b7} {}", plural(messages, "message", "messages"))
        } else {
            "Synced".to_owned()
        };

        // While there is work: the work, then what failed. Otherwise the
        // last two that finished, failures first.
        let listed: Vec<&Job> = if active.is_empty() {
            failed
                .iter()
                .copied()
                .chain(
                    done.iter()
                        .copied()
                        .filter(|job| job.state != JobState::Failed),
                )
                .take(2)
                .collect()
        } else {
            active
                .iter()
                .copied()
                .chain(failed.iter().copied())
                .collect()
        };
        View {
            busy: !active.is_empty(),
            summary,
            showing: self.expanded && !active.is_empty(),
            more: listed.len().saturating_sub(MAX_ROWS),
            rows: listed
                .into_iter()
                .take(MAX_ROWS)
                .map(|job| Row {
                    chat_id: job.chat_id.clone(),
                    detail: detail(job),
                    done: finished(job),
                    failed: job.state == JobState::Failed,
                    queued: job.state == JobState::Queued,
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bb_core::history::sync::JobKind;

    fn job(chat: &str, state: JobState) -> Job {
        Job {
            chat_id: chat.to_owned(),
            state,
            kind: JobKind::Sync,
            pages: 0,
            fetched: 0,
            walked: false,
            complete: false,
            stalled: false,
            tombstoned: 0,
            recent: false,
            error: None,
            started_at: 0,
            updated_at: 0,
        }
    }

    fn walking(chat: &str, pages: u32, fetched: u64) -> Job {
        Job {
            pages,
            fetched,
            walked: true,
            ..job(chat, JobState::Backfilling)
        }
    }

    #[test]
    fn the_line_beside_a_chat_says_how_far_it_is() {
        assert_eq!(detail(&job("c", JobState::Queued)), "Queued");
        assert_eq!(detail(&job("c", JobState::Started)), "Starting");
        assert_eq!(
            detail(&job("c", JobState::Backfilling)),
            "Fetching older messages"
        );
        assert_eq!(detail(&job("c", JobState::Done)), "Up to date");
        assert_eq!(detail(&walking("c", 1, 1)), "1 page \u{b7} 1 message");
        assert_eq!(detail(&walking("c", 3, 120)), "3 pages \u{b7} 120 messages");
        assert_eq!(detail(&walking("c", 2, 0)), "2 pages");
        let failed = Job {
            error: Some("no bridge".to_owned()),
            pages: 4,
            ..job("c", JobState::Failed)
        };
        assert_eq!(detail(&failed), "no bridge");
        assert_eq!(detail(&job("c", JobState::Failed)), "failed");
    }

    #[test]
    fn with_nothing_going_on_the_panel_says_synced() {
        let mut panel = Panel::new();
        let view = panel.view(0);
        assert_eq!(
            (view.busy, view.showing, view.summary.as_str()),
            (false, false, "Synced")
        );
        assert!(view.rows.is_empty());
        panel.set_messages(1);
        assert_eq!(panel.view(0).summary, "Synced \u{b7} 1 message");
        panel.set_messages(48213);
        assert_eq!(panel.view(0).summary, "Synced \u{b7} 48213 messages");
    }

    #[test]
    fn a_quick_top_up_gets_no_row_and_a_long_one_does() {
        let mut panel = Panel::new();
        panel.ingest(job("c1", JobState::Started), 1000);
        // Not worth showing yet: the panel stays as it was.
        let view = panel.view(1100);
        assert_eq!((view.busy, view.summary.as_str()), (false, "Synced"));
        assert!(panel.syncing("c1"));
        assert_eq!(panel.next_change(1100), Some(605));
        // Done within the time: it never had a row.
        panel.ingest(job("c1", JobState::Done), 1300);
        assert!(!panel.view(5000).busy);
        assert!(!panel.syncing("c1"));

        let mut panel = Panel::new();
        panel.ingest(job("c1", JobState::Started), 1000);
        let view = panel.view(1700);
        assert_eq!((view.busy, view.showing), (true, true));
        assert_eq!(view.summary, "Syncing 1");
        assert_eq!(view.rows.len(), 1);
        assert_eq!(
            (
                view.rows[0].chat_id.as_str(),
                view.rows[0].detail.as_str(),
                view.rows[0].done
            ),
            ("c1", "Starting", false)
        );
    }

    #[test]
    fn a_job_that_walks_the_chat_or_failed_shows_at_once() {
        let mut panel = Panel::new();
        panel.ingest(walking("c1", 2, 80), 1000);
        assert!(panel.view(1000).busy);
        let mut panel = Panel::new();
        panel.ingest(job("c2", JobState::Failed), 1000);
        let view = panel.view(1000);
        // A failure alone is not work going on, and it is said.
        assert_eq!((view.busy, view.showing), (false, false));
        assert_eq!(view.summary, "1 chat could not be synced");
    }

    #[test]
    fn the_summary_counts_what_runs_and_what_waits() {
        let mut panel = Panel::new();
        panel.ingest(walking("a", 1, 10), 0);
        panel.ingest(walking("b", 1, 10), 0);
        panel.ingest(job("c", JobState::Queued), 0);
        assert_eq!(panel.view(1000).summary, "Syncing 2 of 3");
        let mut waiting = Panel::new();
        waiting.ingest(job("a", JobState::Queued), 0);
        waiting.ingest(job("b", JobState::Queued), 0);
        assert_eq!(waiting.view(1000).summary, "Waiting on 2 chats");
        let mut one = Panel::new();
        one.ingest(job("a", JobState::Queued), 0);
        assert_eq!(one.view(1000).summary, "Waiting on 1 chat");
    }

    #[test]
    fn rows_are_the_work_in_the_order_it_came_then_failures_and_no_more_than_six() {
        let mut panel = Panel::new();
        for n in 0..8 {
            panel.ingest(walking(&format!("c{n}"), 1, 1), n);
        }
        panel.ingest(job("bad", JobState::Failed), 9);
        panel.ingest(job("fine", JobState::Done), 9);
        // A job heard of again keeps its place.
        panel.ingest(walking("c0", 5, 500), 10);
        let view = panel.view(2000);
        let ids: Vec<&str> = view.rows.iter().map(|r| r.chat_id.as_str()).collect();
        assert_eq!(ids, ["c0", "c1", "c2", "c3", "c4", "c5"]);
        assert_eq!(view.rows[0].detail, "5 pages \u{b7} 500 messages");
        // Eight at work and the failure: nine listed, three not shown.
        assert_eq!(view.more, 3);
        assert_eq!(view.summary, "Syncing 8");
    }

    #[test]
    fn the_list_folds_by_itself_a_while_after_the_work_ends() {
        let mut panel = Panel::new();
        panel.ingest(walking("a", 1, 10), 0);
        assert!(panel.view(100).showing);
        panel.ingest(job("a", JobState::Done), 1000);
        panel.tick(1000);
        assert_eq!(panel.next_change(1000), Some(COLLAPSE_MS));
        panel.tick(4999);
        // New work inside the time keeps it open.
        panel.ingest(walking("b", 1, 10), 4999);
        panel.tick(4999);
        assert!(panel.view(9000).showing);
        panel.ingest(job("b", JobState::Done), 9000);
        panel.tick(9000);
        panel.tick(13_000);
        // Folded: the next work does not show its rows until it is
        // unfolded... which new visible work does by itself.
        panel.ingest(walking("c", 1, 10), 14_000);
        panel.tick(14_000);
        assert!(panel.view(14_000).showing);
    }

    #[test]
    fn the_caret_folds_the_list_and_then_the_panel_leaves_it_alone() {
        let mut panel = Panel::new();
        panel.ingest(walking("a", 1, 10), 0);
        panel.toggle(100);
        let view = panel.view(100);
        // Still busy, and the summary still says so; the rows are away.
        assert_eq!((view.busy, view.showing), (true, false));
        assert_eq!(view.summary, "Syncing 1");
        // More work does not force it open again.
        panel.ingest(walking("b", 1, 10), 200);
        panel.tick(200);
        assert!(!panel.view(200).showing);
        panel.toggle(300);
        assert!(panel.view(300).showing);
        // And it does not fold by itself after the work ends.
        panel.ingest(job("a", JobState::Done), 400);
        panel.ingest(job("b", JobState::Done), 400);
        panel.tick(400);
        panel.tick(60_000);
        assert_eq!(panel.next_change(60_000), None);
        panel.ingest(walking("c", 1, 10), 60_001);
        assert!(panel.view(60_001).showing);
    }

    #[test]
    fn only_the_most_recent_finished_jobs_are_kept() {
        let mut panel = Panel::new();
        panel.ingest(walking("live", 1, 1), 0);
        for n in 0..(RECENT_JOBS as u64 + 20) {
            let done = Job {
                updated_at: n,
                ..job(&format!("c{n}"), JobState::Done)
            };
            panel.ingest(done, n);
        }
        assert_eq!(panel.jobs.len(), RECENT_JOBS);
        assert!(panel.syncing("live"), "work in hand is never dropped");
        assert!(panel.jobs.iter().any(|(job, _)| job.chat_id == "c69"));
        assert!(!panel.jobs.iter().any(|(job, _)| job.chat_id == "c0"));
    }

    #[test]
    fn a_reading_of_all_jobs_does_not_undo_newer_news() {
        let at = |state, updated_at| Job {
            updated_at,
            ..walking_in("c", state)
        };
        let mut panel = Panel::new();
        // The event that the job is done came first; the reading was
        // taken before it and arrives after.
        panel.ingest(at(JobState::Done, 500), 1000);
        panel.ingest_snapshot(at(JobState::Backfilling, 400), 1001);
        assert!(!panel.working());
        assert!(!panel.view(100_000).busy);
        // A reading that is newer, or of a chat not heard of, is taken.
        panel.ingest_snapshot(at(JobState::Backfilling, 600), 1002);
        assert!(panel.working());
        panel.ingest_snapshot(walking("other", 1, 1), 1003);
        assert!(panel.syncing("other"));
    }

    fn walking_in(chat: &str, state: JobState) -> Job {
        Job {
            walked: true,
            ..job(chat, state)
        }
    }

    #[test]
    fn a_chat_that_syncs_again_has_to_earn_its_row_again() {
        let mut panel = Panel::new();
        panel.ingest(job("c", JobState::Started), 0);
        panel.ingest(job("c", JobState::Done), 300);
        // Opened again a minute later: a quick top-up, like the first.
        panel.ingest(job("c", JobState::Queued), 60_000);
        assert!(!panel.view(60_100).busy, "shown before it lasted");
        assert_eq!(panel.next_change(60_100), Some(605));
        panel.ingest(job("c", JobState::Started), 60_200);
        assert!(!panel.view(60_300).busy);
        assert!(panel.view(60_700).busy);
    }

    #[test]
    fn a_row_says_whether_its_chat_only_waits() {
        let mut panel = Panel::new();
        panel.ingest(walking("a", 1, 10), 0);
        panel.ingest(walking_in("b", JobState::Queued), 0);
        let view = panel.view(0);
        assert_eq!(
            view.rows.iter().map(|row| row.queued).collect::<Vec<_>>(),
            [false, true]
        );
    }
}
