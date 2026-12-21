//! Decides which scene plays, and puts transitions in between.
//!
//! The app says what Codex is doing ([`Activity`]); the animator never jumps
//! straight there. Thinking → typing goes through "idea" (the bulb) and
//! "laptop out"; typing → done goes through "laptop in" and then a happy hop.
//! One-off scenes always play to the end before the next change.

use crate::scene::Scene;

/// A new activity must stay the same this long (seconds) before the ghost
/// reacts. Short blips (a 0.2 s command between two texts) are ignored.
pub const STABLE: f64 = 0.4;

/// The least time a looping scene plays before it may change, so the ghost
/// doesn't take out the laptop only to put it away right again.
pub fn min_dwell(scene: Scene) -> f64 {
    match scene {
        Scene::Thinking => 1.0,
        Scene::Typing | Scene::Terminal => 1.6,
        _ => 0.0,
    }
}

/// What Codex is doing right now, as the app sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activity {
    /// Nothing going on.
    Idle,
    /// Working, but no text or command yet.
    Thinking,
    /// Writing text.
    Typing,
    /// Running a command.
    Command,
    /// The turn just finished.
    Done,
    /// The turn failed.
    Failed,
    /// Codex waits for the user to allow something.
    Asking,
    /// The user just said no.
    Declined,
}

/// Where the animation is and since when.
#[derive(Debug, Clone, PartialEq)]
pub struct Animator {
    scene: Scene,
    /// Seconds (app time) when the current scene started.
    since: f64,
    /// For one-off scenes: what comes after them.
    next: Option<Scene>,
    /// The activity last reported, and since when it hasn't changed.
    seen: Activity,
    seen_since: f64,
}

impl Default for Animator {
    fn default() -> Self {
        Animator {
            scene: Scene::Idle,
            since: 0.0,
            next: None,
            seen: Activity::Idle,
            seen_since: 0.0,
        }
    }
}

/// Is the laptop out in this scene?
fn laptop_out(scene: Scene) -> bool {
    matches!(scene, Scene::Typing | Scene::Terminal)
}

/// The looping scene for a working activity.
fn work_scene(activity: Activity) -> Option<Scene> {
    match activity {
        Activity::Typing => Some(Scene::Typing),
        Activity::Command => Some(Scene::Terminal),
        _ => None,
    }
}

impl Animator {
    /// Move on: call once per frame with what's going on and the time now.
    /// Returns the scene to draw and how long it has been playing.
    pub fn update(&mut self, activity: Activity, now: f64) -> (Scene, f32) {
        if activity != self.seen {
            self.seen = activity;
            self.seen_since = now;
        }

        // A one-off scene that's over hands over to what comes next.
        if let Some(duration) = self.scene.duration()
            && now - self.since >= duration as f64
        {
            let next = self.next.take().unwrap_or(match self.scene {
                Scene::Idea => Scene::LaptopOut,
                _ => Scene::Idle,
            });
            self.go(next, now);
            // LaptopOut leads to the work scene it was opened for.
            if next == Scene::LaptopOut {
                self.next = work_scene(activity).or(Some(Scene::Typing));
            }
        }

        // One-off scenes finish first. Looping scenes react once they have
        // played long enough and the new activity has settled. From idle
        // the ghost reacts at once, so starting feels quick.
        let looping = self.scene.duration().is_none();
        let settled = now - self.seen_since >= STABLE;
        let dwelled = now - self.since >= min_dwell(self.scene);
        // A question for the user, or their "no", shows at once.
        let urgent = matches!(activity, Activity::Asking | Activity::Declined);
        if looping && (self.scene == Scene::Idle || urgent || (settled && dwelled)) {
            self.react(activity, now);
        }
        (self.scene, (now - self.since).max(0.0) as f32)
    }

    /// Is there something to show in the chat (not just idling)?
    pub fn is_active(&self) -> bool {
        self.scene != Scene::Idle
    }

    pub fn scene(&self) -> Scene {
        self.scene
    }

    /// Back to idle, e.g. when another chat opens.
    pub fn reset(&mut self) {
        *self = Animator::default();
    }

    fn go(&mut self, scene: Scene, now: f64) {
        self.scene = scene;
        self.since = now;
    }

    /// Play `scene` once, then `next`.
    fn play(&mut self, scene: Scene, next: Option<Scene>, now: f64) {
        self.go(scene, now);
        self.next = next;
    }

    fn react(&mut self, activity: Activity, now: f64) {
        let here = self.scene;
        match activity {
            Activity::Idle => {
                if laptop_out(here) {
                    self.play(Scene::LaptopIn, Some(Scene::Idle), now);
                } else if here != Scene::Idle {
                    self.go(Scene::Idle, now);
                }
            }
            Activity::Thinking => {
                if laptop_out(here) {
                    self.play(Scene::LaptopIn, Some(Scene::Thinking), now);
                } else if here != Scene::Thinking {
                    self.go(Scene::Thinking, now);
                }
            }
            Activity::Typing | Activity::Command => {
                let work = work_scene(activity).unwrap_or(Scene::Typing);
                if laptop_out(here) {
                    // The laptop is already out: only the screen changes.
                    if here != work {
                        self.go(work, now);
                    }
                } else {
                    // The idea first, then take out the laptop.
                    self.play(Scene::Idea, None, now);
                }
            }
            Activity::Asking => {
                if laptop_out(here) {
                    self.play(Scene::LaptopIn, Some(Scene::Asking), now);
                } else if here != Scene::Asking {
                    self.go(Scene::Asking, now);
                }
            }
            Activity::Declined => {
                if laptop_out(here) {
                    self.play(Scene::LaptopIn, Some(Scene::Declined), now);
                } else if here != Scene::Declined {
                    self.play(Scene::Declined, None, now);
                }
            }
            Activity::Done | Activity::Failed => {
                let end = if activity == Activity::Done {
                    Scene::Done
                } else {
                    Scene::Failed
                };
                match here {
                    s if laptop_out(s) => self.play(Scene::LaptopIn, Some(end), now),
                    Scene::Thinking => self.play(end, Some(Scene::Idle), now),
                    // Already idle: an old, finished chat. Nothing to celebrate.
                    _ => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{IDEA_TIME, LAPTOP_OUT_TIME};

    /// Run the animator from `start` for `seconds` with one activity and
    /// collect every scene it shows, without repeats.
    fn run(a: &mut Animator, activity: Activity, start: f64, seconds: f64) -> Vec<Scene> {
        let mut seen = Vec::new();
        let mut t = start;
        while t <= start + seconds {
            let (scene, _) = a.update(activity, t);
            if seen.last() != Some(&scene) {
                seen.push(scene);
            }
            t += 1.0 / 60.0;
        }
        seen
    }

    /// Get the animator to typing with the laptop out.
    fn typing(a: &mut Animator) -> f64 {
        run(a, Activity::Typing, 0.0, 4.0);
        assert_eq!(a.scene(), Scene::Typing);
        4.0
    }

    #[test]
    fn think_then_type_goes_through_the_idea_and_the_laptop() {
        let mut a = Animator::default();
        assert_eq!(
            run(&mut a, Activity::Thinking, 0.0, 1.5),
            vec![Scene::Thinking]
        );
        let seen = run(&mut a, Activity::Typing, 1.5, 3.0);
        assert_eq!(
            seen,
            vec![
                Scene::Thinking,
                Scene::Idea,
                Scene::LaptopOut,
                Scene::Typing
            ]
        );
    }

    #[test]
    fn typing_to_command_keeps_the_laptop_out() {
        let mut a = Animator::default();
        let t = typing(&mut a);
        assert_eq!(
            run(&mut a, Activity::Command, t, 2.0),
            vec![Scene::Typing, Scene::Terminal]
        );
    }

    #[test]
    fn finishing_packs_the_laptop_away_and_celebrates() {
        let mut a = Animator::default();
        let t = typing(&mut a);
        let seen = run(&mut a, Activity::Done, t, 3.0);
        assert_eq!(
            seen,
            vec![Scene::Typing, Scene::LaptopIn, Scene::Done, Scene::Idle]
        );
        assert!(!a.is_active());
    }

    #[test]
    fn going_back_to_thinking_closes_the_laptop_first() {
        let mut a = Animator::default();
        let t = typing(&mut a);
        let seen = run(&mut a, Activity::Thinking, t, 2.0);
        assert_eq!(seen, vec![Scene::Typing, Scene::LaptopIn, Scene::Thinking]);
    }

    #[test]
    fn short_blips_are_ignored() {
        let mut a = Animator::default();
        let t = typing(&mut a);
        // A command for 0.2 s, then typing again: the screen never changes.
        let mut seen = run(&mut a, Activity::Command, t, 0.2);
        seen.extend(run(&mut a, Activity::Typing, t + 0.2, 2.0));
        assert!(seen.iter().all(|s| *s == Scene::Typing), "{seen:?}");
    }

    #[test]
    fn the_laptop_stays_out_for_a_while_even_if_codex_is_quick() {
        let mut a = Animator::default();
        // Typing starts, the laptop comes out...
        run(
            &mut a,
            Activity::Typing,
            0.0,
            (IDEA_TIME + LAPTOP_OUT_TIME) as f64 + 0.05,
        );
        assert_eq!(a.scene(), Scene::Typing);
        let typing_since = a.since;
        // ...and Codex is done right away. The ghost keeps typing a moment.
        let mut t = typing_since;
        while a.update(Activity::Done, t).0 == Scene::Typing {
            t += 1.0 / 60.0;
        }
        assert!(t - typing_since >= min_dwell(Scene::Typing) - 0.02);
    }

    #[test]
    fn one_off_scenes_are_never_cut_short() {
        let mut a = Animator::default();
        a.update(Activity::Typing, 0.0);
        assert_eq!(a.scene(), Scene::Idea);
        let (scene, _) = a.update(Activity::Done, (IDEA_TIME / 2.0) as f64);
        assert_eq!(scene, Scene::Idea);
        let (scene, _) = a.update(Activity::Done, (IDEA_TIME + LAPTOP_OUT_TIME / 2.0) as f64);
        assert_eq!(scene, Scene::LaptopOut);
    }

    #[test]
    fn an_old_finished_chat_stays_calm() {
        let mut a = Animator::default();
        assert_eq!(run(&mut a, Activity::Done, 0.0, 2.0), vec![Scene::Idle]);
    }

    #[test]
    fn a_question_shows_at_once_and_a_no_shakes_the_head() {
        let mut a = Animator::default();
        let t = typing(&mut a);
        // Asking interrupts typing right away: laptop in, then the sign.
        let seen = run(&mut a, Activity::Asking, t, 1.5);
        assert_eq!(seen, vec![Scene::LaptopIn, Scene::Asking]);
        // "No": a head shake, then back to whatever comes next.
        let seen = run(&mut a, Activity::Declined, t + 1.5, 0.3);
        assert_eq!(seen, vec![Scene::Declined]);
        let seen = run(&mut a, Activity::Thinking, t + 1.8, 1.5);
        assert_eq!(seen.first(), Some(&Scene::Declined));
        assert_eq!(seen.last(), Some(&Scene::Thinking));
    }
}
