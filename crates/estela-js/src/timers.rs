//! The timer queue behind `setTimeout`/`setInterval`.
//!
//! The queue runs on a virtual millisecond clock the caller feeds it,
//! so tests never sleep and the shell decides how time passes (the
//! window event loop in real time, a bounded drain for screenshots).
//! Callbacks are plain JS values; whoever owns the queue calls them.

use crate::interp::Value;

// una pagina no puede llenar la memoria a puro timer
const MAX_TIMERS: usize = 10_000;
// como en HTML: despues de 5 niveles de anidamiento el minimo es 4ms,
// para que un setTimeout recursivo no se vuelva un loop ocupado
const NESTING_LIMIT: u32 = 5;
const NESTED_MIN_MS: u64 = 4;

struct Timer {
    id: u32,
    deadline_ms: u64,
    interval_ms: Option<u64>,
    callback: Value,
    args: Vec<Value>,
    nesting: u32,
}

/// A timer whose time came: call `callback` with `args`. `nesting` is
/// the level this callback runs at, so timers it schedules can clamp.
pub struct DueTimer {
    pub id: u32,
    pub callback: Value,
    pub args: Vec<Value>,
    pub nesting: u32,
}

#[derive(Default)]
pub struct TimerQueue {
    next_id: u32,
    timers: Vec<Timer>,
}

impl TimerQueue {
    pub fn new() -> TimerQueue {
        TimerQueue::default()
    }

    /// Schedule `callback` `delay_ms` from `now_ms`. Repeating timers
    /// fire every `delay_ms` until cleared. Ids share one pool, so
    /// `clearTimeout` can cancel an interval and the other way round,
    /// like in a browser. Returns 0 when the queue is full and the
    /// timer was dropped.
    pub fn schedule(
        &mut self,
        callback: Value,
        delay_ms: f64,
        repeat: bool,
        args: Vec<Value>,
        now_ms: u64,
        nesting: u32,
    ) -> u32 {
        if self.timers.len() >= MAX_TIMERS {
            return 0;
        }
        let delay = clamp_delay(delay_ms, nesting);
        self.next_id += 1;
        let id = self.next_id;
        self.timers.push(Timer {
            id,
            deadline_ms: now_ms.saturating_add(delay),
            interval_ms: repeat.then_some(delay.max(1)),
            callback,
            args,
            nesting,
        });
        id
    }

    /// Cancel a pending timer. False when the id is unknown or the
    /// timer already fired — clearing twice is not an error in JS.
    pub fn clear(&mut self, id: u32) -> bool {
        let before = self.timers.len();
        self.timers.retain(|timer| timer.id != id);
        self.timers.len() != before
    }

    pub fn is_empty(&self) -> bool {
        self.timers.is_empty()
    }

    pub fn len(&self) -> usize {
        self.timers.len()
    }

    /// When the next timer fires, on the same clock `schedule` got.
    pub fn next_deadline(&self) -> Option<u64> {
        self.timers.iter().map(|timer| timer.deadline_ms).min()
    }

    /// Take the earliest timer due at `now_ms` (ties go to the one
    /// scheduled first). Intervals stay in the queue with their next
    /// deadline moved past `now_ms`, so a long pause does not replay
    /// every missed beat at once.
    pub fn pop_due(&mut self, now_ms: u64) -> Option<DueTimer> {
        let index = self
            .timers
            .iter()
            .enumerate()
            .filter(|(_, timer)| timer.deadline_ms <= now_ms)
            .min_by_key(|(_, timer)| (timer.deadline_ms, timer.id))
            .map(|(index, _)| index)?;
        let timer = &mut self.timers[index];
        let due = DueTimer {
            id: timer.id,
            callback: timer.callback.clone(),
            args: timer.args.clone(),
            nesting: timer.nesting,
        };
        match timer.interval_ms {
            Some(interval) => {
                timer.nesting += 1;
                let step = if timer.nesting > NESTING_LIMIT {
                    interval.max(NESTED_MIN_MS)
                } else {
                    interval
                };
                while timer.deadline_ms <= now_ms {
                    timer.deadline_ms = timer.deadline_ms.saturating_add(step);
                }
            }
            None => {
                self.timers.remove(index);
            }
        }
        Some(due)
    }
}

// NaN y negativos cuentan como 0, como en un navegador; delays
// gigantes se topan para que la suma con el reloj no desborde
fn clamp_delay(delay_ms: f64, nesting: u32) -> u64 {
    let delay = if delay_ms.is_finite() && delay_ms > 0.0 {
        delay_ms.min(i32::MAX as f64) as u64
    } else {
        0
    };
    if nesting > NESTING_LIMIT {
        delay.max(NESTED_MIN_MS)
    } else {
        delay
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(value: &Value) -> f64 {
        value.to_number()
    }

    #[test]
    fn due_timers_fire_in_deadline_order() {
        let mut queue = TimerQueue::new();
        queue.schedule(Value::Number(30.0), 30.0, false, vec![], 0, 0);
        queue.schedule(Value::Number(10.0), 10.0, false, vec![], 0, 0);
        queue.schedule(Value::Number(20.0), 20.0, false, vec![], 0, 0);
        assert_eq!(queue.next_deadline(), Some(10));
        assert!(queue.pop_due(9).is_none());
        let fired: Vec<f64> = std::iter::from_fn(|| queue.pop_due(30))
            .map(|due| number(&due.callback))
            .collect();
        assert_eq!(fired, vec![10.0, 20.0, 30.0]);
        assert!(queue.is_empty());
    }

    #[test]
    fn same_deadline_fires_in_schedule_order() {
        let mut queue = TimerQueue::new();
        queue.schedule(Value::Str("first".into()), 0.0, false, vec![], 0, 0);
        queue.schedule(Value::Str("second".into()), 0.0, false, vec![], 0, 0);
        assert_eq!(queue.pop_due(0).unwrap().callback.to_js_string(), "first");
        assert_eq!(queue.pop_due(0).unwrap().callback.to_js_string(), "second");
    }

    #[test]
    fn clear_cancels_timeouts_and_intervals_alike() {
        let mut queue = TimerQueue::new();
        let timeout = queue.schedule(Value::Null, 5.0, false, vec![], 0, 0);
        let interval = queue.schedule(Value::Null, 5.0, true, vec![], 0, 0);
        assert_ne!(timeout, interval);
        assert!(queue.clear(timeout));
        assert!(queue.clear(interval));
        assert!(!queue.clear(interval));
        assert!(queue.pop_due(100).is_none());
    }

    #[test]
    fn intervals_repeat_and_skip_missed_beats() {
        let mut queue = TimerQueue::new();
        queue.schedule(Value::Null, 10.0, true, vec![], 0, 0);
        assert!(queue.pop_due(10).is_some());
        assert_eq!(queue.next_deadline(), Some(20));
        // el reloj salto hasta 95: un solo disparo y el siguiente
        // queda en 100, no se repiten los beats perdidos
        assert!(queue.pop_due(95).is_some());
        assert!(queue.pop_due(95).is_none());
        assert_eq!(queue.next_deadline(), Some(100));
    }

    #[test]
    fn nested_timers_get_the_4ms_floor() {
        let mut queue = TimerQueue::new();
        queue.schedule(Value::Null, 0.0, false, vec![], 100, 6);
        assert_eq!(queue.next_deadline(), Some(104));
        let mut shallow = TimerQueue::new();
        shallow.schedule(Value::Null, 0.0, false, vec![], 100, 5);
        assert_eq!(shallow.next_deadline(), Some(100));
    }

    #[test]
    fn weird_delays_clamp_like_a_browser() {
        let mut queue = TimerQueue::new();
        queue.schedule(Value::Null, -50.0, false, vec![], 7, 0);
        queue.schedule(Value::Null, f64::NAN, false, vec![], 7, 0);
        assert_eq!(queue.next_deadline(), Some(7));
        let mut huge = TimerQueue::new();
        huge.schedule(Value::Null, 1e30, false, vec![], 0, 0);
        assert_eq!(huge.next_deadline(), Some(i32::MAX as u64));
    }

    #[test]
    fn args_ride_along_with_the_callback() {
        let mut queue = TimerQueue::new();
        queue.schedule(
            Value::Null,
            0.0,
            false,
            vec![Value::Str("hola".into()), Value::Number(42.0)],
            0,
            0,
        );
        let due = queue.pop_due(0).unwrap();
        assert_eq!(due.args[0].to_js_string(), "hola");
        assert_eq!(number(&due.args[1]), 42.0);
    }

    #[test]
    fn a_full_queue_drops_new_timers() {
        let mut queue = TimerQueue::new();
        for _ in 0..MAX_TIMERS {
            assert_ne!(queue.schedule(Value::Null, 0.0, false, vec![], 0, 0), 0);
        }
        assert_eq!(queue.schedule(Value::Null, 0.0, false, vec![], 0, 0), 0);
        assert_eq!(queue.len(), MAX_TIMERS);
    }
}
