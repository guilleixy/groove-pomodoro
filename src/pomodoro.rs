/// The phase the pomodoro is currently in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum Phase {
    Work,
    ShortBreak,
    LongBreak,
}

/// User-configurable durations.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub struct Settings {
    pub work_minutes: u32,
    pub short_break_minutes: u32,
    pub long_break_minutes: u32,
    pub rounds_before_long_break: u32,
    pub auto_start_next: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            work_minutes: 25,
            short_break_minutes: 5,
            long_break_minutes: 15,
            rounds_before_long_break: 4,
            auto_start_next: false,
        }
    }
}

/// Pomodoro state machine. Time is driven externally via [`Pomodoro::tick`].
#[derive(serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub struct Pomodoro {
    pub settings: Settings,
    phase: Phase,
    /// Seconds left in the current phase.
    remaining: f64,
    /// Work sessions finished in the current cycle.
    rounds_done: u32,
    /// Work sessions finished in total.
    total_completed: u32,
    /// With an album: the focus blocks it's split into, as (start, end) seconds of the album.
    /// The cycle has one work session per block.
    album_blocks: Option<Vec<(f64, f64)>>,

    #[serde(skip)]
    running: bool,
    #[serde(skip)]
    last_time: Option<f64>,
}

impl Default for Pomodoro {
    fn default() -> Self {
        let settings = Settings::default();
        let remaining = f64::from(settings.work_minutes) * 60.0;
        Self {
            settings,
            phase: Phase::Work,
            remaining,
            rounds_done: 0,
            total_completed: 0,
            album_blocks: None,
            running: false,
            last_time: None,
        }
    }
}

impl Pomodoro {
    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn total_completed(&self) -> u32 {
        self.total_completed
    }

    pub fn duration(&self, phase: Phase) -> f64 {
        if let (Phase::Work, Some((start, end))) = (phase, self.current_block()) {
            return (end - start).max(1.0);
        }
        let minutes = match phase {
            Phase::Work => self.settings.work_minutes,
            Phase::ShortBreak => self.settings.short_break_minutes,
            Phase::LongBreak => self.settings.long_break_minutes,
        };
        f64::from(minutes.max(1)) * 60.0
    }

    /// `mm:ss` of the time left.
    pub fn remaining_text(&self) -> String {
        let secs = self.remaining.max(0.0).ceil() as u64;
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }

    /// True if the current phase hasn't been started yet.
    pub fn is_fresh(&self) -> bool {
        (self.remaining - self.duration(self.phase)).abs() < 1e-6
    }

    /// Seconds left in the current phase.
    pub fn remaining(&self) -> f64 {
        self.remaining.max(0.0)
    }

    /// Seconds elapsed in the current phase.
    pub fn elapsed(&self) -> f64 {
        (self.duration(self.phase) - self.remaining).max(0.0)
    }

    /// Jump to `elapsed` seconds into the current phase.
    pub fn seek(&mut self, elapsed: f64) {
        let duration = self.duration(self.phase);
        self.remaining = (duration - elapsed).clamp(0.0, duration);
        self.last_time = None;
    }

    pub fn has_album(&self) -> bool {
        self.album_blocks.is_some()
    }

    /// Split the work into the blocks of an album (see `Album::split`), or `None` to use
    /// the settings. A different plan restarts the cycle; the same one changes nothing.
    pub fn set_album_blocks(&mut self, blocks: Option<Vec<(f64, f64)>>) {
        if self.album_blocks != blocks {
            self.album_blocks = blocks;
            self.reset_cycle();
        }
    }

    /// The album block of the current (or next) work session.
    fn current_block(&self) -> Option<(f64, f64)> {
        let blocks = self.album_blocks.as_ref()?;
        blocks
            .get(self.rounds_done as usize)
            .or(blocks.last())
            .copied()
    }

    /// Where we are in the album, in seconds. During breaks the album waits where the next
    /// block starts.
    pub fn album_position(&self) -> Option<f64> {
        let blocks = self.album_blocks.as_ref()?;
        Some(match self.phase {
            Phase::Work => self.current_block()?.0 + self.elapsed(),
            Phase::ShortBreak | Phase::LongBreak => blocks
                .get(self.rounds_done as usize)
                .map_or(blocks.last()?.1, |b| b.0),
        })
    }

    /// Album seconds where one focus block ends and the next starts.
    pub fn album_cuts(&self) -> Vec<f64> {
        self.album_blocks
            .iter()
            .flatten()
            .skip(1)
            .map(|&(start, _)| start)
            .collect()
    }

    /// Jump to `position` seconds into the album, moving to the block that holds it.
    pub fn seek_album(&mut self, position: f64) {
        let Some(blocks) = &self.album_blocks else {
            return;
        };
        let index = blocks
            .iter()
            .position(|&(_, end)| position < end)
            .unwrap_or(blocks.len().saturating_sub(1));
        let start = blocks.get(index).map_or(0.0, |b| b.0);
        self.rounds_done = index as u32;
        self.seek(position - start);
    }

    /// Work sessions per cycle: one per album block, or the setting without an album.
    fn rounds(&self) -> u32 {
        match &self.album_blocks {
            Some(blocks) => (blocks.len() as u32).max(1),
            None => self.settings.rounds_before_long_break.max(1),
        }
    }

    pub fn toggle(&mut self) {
        self.running = !self.running;
        self.last_time = None;
    }

    /// Restart the current phase.
    pub fn reset(&mut self) {
        self.running = false;
        self.last_time = None;
        self.remaining = self.duration(self.phase);
    }

    /// Start over from the first work session of a cycle.
    pub fn reset_cycle(&mut self) {
        self.phase = Phase::Work;
        self.rounds_done = 0;
        self.reset();
    }

    /// Jump to the next phase without counting the current one as completed.
    pub fn skip(&mut self) {
        if self.phase == Phase::Work && self.has_album() {
            // The album moves on to its next block (still not counted as completed).
            self.rounds_done += 1;
        }
        let next = self.next_phase();
        self.enter(next, false);
    }

    /// Advance the clock. `now` is a monotonic time in seconds (e.g. `egui::InputState::time`).
    /// Returns the phase that just finished, if any.
    pub fn tick(&mut self, now: f64) -> Option<Phase> {
        if !self.running {
            self.last_time = None;
            return None;
        }
        let dt = self.last_time.map_or(0.0, |last| (now - last).max(0.0));
        self.last_time = Some(now);
        self.remaining -= dt;

        if self.remaining > 0.0 {
            return None;
        }

        let finished = self.phase;
        if finished == Phase::Work {
            self.rounds_done += 1;
            self.total_completed += 1;
        }
        let next = self.next_phase();
        let auto = self.settings.auto_start_next;
        self.enter(next, auto);
        Some(finished)
    }

    fn next_phase(&self) -> Phase {
        match self.phase {
            Phase::Work => {
                // Without an album, a skipped work session doesn't count towards the cycle.
                if self.rounds_done >= self.rounds() {
                    Phase::LongBreak
                } else {
                    Phase::ShortBreak
                }
            }
            Phase::ShortBreak | Phase::LongBreak => Phase::Work,
        }
    }

    fn enter(&mut self, phase: Phase, running: bool) {
        if self.phase == Phase::LongBreak {
            self.rounds_done = 0;
        }
        self.phase = phase;
        self.remaining = self.duration(phase);
        self.running = running;
        self.last_time = None;
    }

    /// Dots showing progress through the current cycle.
    pub fn cycle_dots(&self) -> (u32, u32) {
        let rounds = self.rounds();
        let filled = self.rounds_done.min(rounds);
        (filled, rounds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(p: &mut Pomodoro, secs: f64) -> Option<Phase> {
        p.tick(0.0);
        p.tick(secs)
    }

    #[test]
    fn full_cycle_ends_in_long_break() {
        let mut p = Pomodoro::default();
        p.settings.rounds_before_long_break = 2;
        p.reset();

        p.toggle();
        assert_eq!(
            run(&mut p, 25.0 * 60.0),
            Some(Phase::Work),
            "work should finish"
        );
        assert_eq!(p.phase(), Phase::ShortBreak, "first break is short");
        assert!(!p.is_running(), "no auto start by default");

        p.toggle();
        run(&mut p, 5.0 * 60.0);
        p.toggle();
        run(&mut p, 25.0 * 60.0);
        assert_eq!(
            p.phase(),
            Phase::LongBreak,
            "after 2 rounds comes a long break"
        );
        assert_eq!(p.total_completed(), 2, "two sessions completed");

        p.toggle();
        run(&mut p, 15.0 * 60.0);
        assert_eq!(p.phase(), Phase::Work, "back to work");
        assert_eq!(p.cycle_dots().0, 0, "cycle restarted");
    }

    #[test]
    fn skipping_work_does_not_count() {
        let mut p = Pomodoro::default();
        p.skip();
        assert_eq!(p.phase(), Phase::ShortBreak, "skip goes to a break");
        assert_eq!(p.total_completed(), 0, "skipped session is not counted");
    }

    #[test]
    fn album_blocks_drive_the_cycle() {
        let mut p = Pomodoro::default();
        p.set_album_blocks(Some(vec![(0.0, 1500.0), (1500.0, 2400.0)]));
        assert_eq!(p.remaining_text(), "25:00", "first block");
        assert_eq!(p.cycle_dots(), (0, 2), "one dot per block");

        p.toggle();
        run(&mut p, 1500.0);
        assert_eq!(p.phase(), Phase::ShortBreak, "break between blocks");
        assert_eq!(
            p.album_position(),
            Some(1500.0),
            "album waits during the break"
        );

        p.toggle();
        run(&mut p, 5.0 * 60.0);
        assert_eq!(p.remaining_text(), "15:00", "second block");

        p.toggle();
        run(&mut p, 900.0);
        assert_eq!(p.phase(), Phase::LongBreak, "album done: long break");
    }

    #[test]
    fn seeking_the_album_moves_between_blocks() {
        let mut p = Pomodoro::default();
        p.set_album_blocks(Some(vec![(0.0, 1500.0), (1500.0, 2400.0)]));
        p.seek_album(1800.0);
        assert_eq!(p.cycle_dots().0, 1, "now in the second block");
        assert_eq!(p.remaining_text(), "10:00", "300 s into a 900 s block");
        assert_eq!(p.album_position(), Some(1800.0), "position is kept");
    }
}
