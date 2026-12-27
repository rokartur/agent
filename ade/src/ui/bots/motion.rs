//! How the bots' figures move (`bots-motion.ts`). A figure is a pose of a few numbers, each on a spring that follows
//! its target, so any move can break into any other. Its eyes sit on a ball and are drawn as seen from the front: they
//! narrow towards the edge and go round the back. What the bot does sets the pose (`pose_of`); a change adds a short
//! move (`change_move`), and at rest one timer has a figure blink or look around now and then. Frames are drawn only
//! while something moves, and without an end only for a bot that works. With reduced motion a figure takes its pose at
//! once.
//!
//! Everything here is numbers; `figure` draws them and gives the figures their frames.

use std::f64::consts::PI;

use super::figures::{Body, MIDDLE, POSES, RAYS, figure_of};
use super::model::BotStatus;

/// What a pose is made of. Lengths are the drawing's units and angles degrees.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    X,
    /// Up is less.
    Y,
    /// Width and height; a squash widens the figure as it lowers it.
    Wide,
    Tall,
    Roll,
    /// Turns the body under the eyes, which stay upright: Agent's mark flies to the right.
    Turn,
    /// Where the eyes look, from the front: right and up.
    Yaw,
    Pitch,
    /// The height of the eyes on the body, how far right of its middle they are, and their size.
    Eyes,
    Over,
    Big,
    /// 1 is open, 0 shut.
    Lid,
    /// How much of the mark's bars shows.
    Bars,
}
use Part::*;

const PARTS: [Part; 13] = [X, Y, Wide, Tall, Roll, Turn, Yaw, Pitch, Eyes, Over, Big, Lid, Bars];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose([f64; PARTS.len()]);

impl Pose {
    pub const REST: Pose = Pose([0., 0., 1., 1., 0., 0., 14., 4., 11.2, 0., 1., 1., 0.]);

    pub fn with(mut self, changes: &[(Part, f64)]) -> Pose {
        for (part, value) in changes {
            self.0[*part as usize] = *value;
        }
        self
    }

    pub fn get(&self, part: Part) -> f64 {
        self.0[part as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eyes {
    Open,
    Joy,
    Shut,
    Sad,
}

/// The body, eyes and pose of a figure.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub body: Body,
    pub eyes: Eyes,
    pub pose: Pose,
}

/// The look for what a bot does.
pub fn pose_of(avatar: u32, status: BotStatus, asleep: bool) -> Look {
    let (drawing, _) = figure_of(avatar);
    let own = Pose::REST.with(&[(Eyes, drawing.eyes())]);
    let (body, eyes, pose) = match status {
        BotStatus::Working => (&POSES.mark, self::Eyes::Open, Pose::REST.with(&[(Turn, 90.), (Eyes, 12.), (Over, 2.2), (Yaw, 0.), (Pitch, 0.), (Bars, 1.)])),
        BotStatus::Asks => (&POSES.bubble, self::Eyes::Open, Pose::REST.with(&[(Eyes, 11.), (Yaw, 0.), (Pitch, 0.), (Big, 1.12)])),
        BotStatus::Failed => (&POSES.puddle, self::Eyes::Sad, Pose::REST.with(&[(Eyes, 14.6), (Yaw, -8.), (Pitch, -4.)])),
        _ if asleep || status == BotStatus::Paused => (drawing.body(), self::Eyes::Shut, own.with(&[(Wide, 1.04), (Tall, 0.9), (Roll, 5.), (Yaw, 8.), (Pitch, -8.)])),
        BotStatus::Unread => (drawing.body(), self::Eyes::Joy, own),
        _ => (drawing.body(), self::Eyes::Open, own),
    };
    Look { body: *body, eyes, pose }
}

/// Keys of a move: after `at` ms the pose's targets change by this much; what a later key leaves out goes home.
type Key = (f64, &'static [(Part, f64)]);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Move {
    Blink,
    BlinkTwice,
    LookLeft,
    LookUp,
    Tilt,
    Stretch,
    Breathe,
    /// Under the pointer.
    Perk,
    Ask,
    /// Work comes: it draws back and takes off.
    Launch,
    /// The work is done: a jump, and the eyes go once around.
    Cheer,
    /// A session was dropped on it: it opens up and swallows.
    Catch,
    Shake,
    Wake,
}

impl Move {
    fn keys(self) -> &'static [Key] {
        const SHUT: &[(Part, f64)] = &[(Lid, -1.)];
        const DOWN: &[(Part, f64)] = &[(Wide, 0.14), (Tall, -0.2), (Y, 1.)];
        const LAND: &[(Part, f64)] = &[(Wide, 0.12), (Tall, -0.14)];
        match self {
            Move::Blink => &[(0., SHUT), (90., &[])],
            Move::BlinkTwice => &[(0., SHUT), (90., &[]), (210., SHUT), (300., &[])],
            Move::LookLeft => &[(0., SHUT), (90., &[]), (91., &[(Yaw, -40.), (Pitch, 3.)]), (1500., &[(Yaw, 8.)]), (2100., &[])],
            Move::LookUp => &[(0., &[(Yaw, 12.), (Pitch, 16.), (Roll, 7.)]), (1400., &[])],
            Move::Tilt => &[(0., &[(Roll, -11.), (Yaw, -16.)]), (1100., &[(Roll, 6.)]), (1700., &[])],
            Move::Stretch => &[(0., LAND), (260., &[(Wide, -0.1), (Tall, 0.13), (Pitch, 12.)]), (760., &[])],
            Move::Breathe => &[(0., &[(Wide, 0.02), (Tall, 0.09)]), (1300., &[])],
            Move::Perk => &[(0., &[(Wide, -0.05), (Tall, 0.09), (Big, 0.14), (Y, -0.8)]), (260., &[])],
            Move::Ask => &[
                (0., DOWN),
                (130., &[(Wide, -0.1), (Tall, 0.12), (Y, -3.)]),
                (330., &[(Y, 0.)]),
                (440., LAND),
                (560., &[]),
                (700., &[(Roll, 8.)]),
                (820., &[(Roll, -8.)]),
                (940., &[]),
            ],
            Move::Launch => &[(0., &[(X, -2.5), (Wide, -0.16), (Tall, 0.06), (Bars, -1.)]), (190., &[(X, 3.5), (Wide, 0.16), (Tall, -0.12)]), (420., &[])],
            Move::Cheer => &[(0., DOWN), (130., &[(Wide, -0.1), (Tall, 0.12), (Y, -5.)]), (330., &[(Y, 0.)]), (440., LAND), (560., &[])],
            Move::Catch => &[
                (0., &[(Tall, 0.2), (Wide, 0.08), (Y, -2.), (Big, 0.3)]),
                (150., &[(Tall, -0.26), (Wide, 0.24), (Y, 1.), (Lid, -0.8)]),
                (300., &[(Tall, 0.12), (Wide, -0.08), (Y, -2.)]),
                (440., &[(Tall, -0.08), (Wide, 0.08)]),
                (560., &[]),
            ],
            Move::Shake => &[(0., &[(Roll, 12.), (Wide, -0.1)]), (90., &[(Roll, -12.), (Wide, -0.1)]), (180., &[(Roll, 8.)]), (270., &[])],
            Move::Wake => &[(0., SHUT), (90., &[]), (160., &[(Wide, -0.1), (Tall, 0.16), (Pitch, 12.)]), (560., &[])],
        }
    }

    /// How many times the eyes go around the body in it.
    fn turns(self) -> f64 {
        if self == Move::Cheer { 1. } else { 0. }
    }
}

/// What a figure at rest does when its turn comes; `chance` is from 0 to 1. A working one has its own motion.
pub fn resting_move(status: BotStatus, asleep: bool, chance: f64) -> Option<Move> {
    Some(match status {
        BotStatus::Working => return None,
        BotStatus::Asks => Move::Ask,
        BotStatus::Failed => Move::Blink,
        _ if asleep || status == BotStatus::Paused => Move::Breathe,
        BotStatus::Unread if chance < 0.7 => Move::Tilt,
        BotStatus::Unread => Move::Stretch,
        _ => {
            let moves = [Move::Blink, Move::Blink, Move::BlinkTwice, Move::LookLeft, Move::LookUp, Move::Tilt, Move::Stretch];
            moves[((chance * moves.len() as f64) as usize).min(moves.len() - 1)]
        }
    })
}

/// What a figure does as its bot goes from one status to another.
pub fn change_move(from: BotStatus, to: BotStatus) -> Option<Move> {
    if from == to {
        return None;
    }
    match to {
        BotStatus::Working => Some(Move::Launch),
        BotStatus::Failed => Some(Move::Shake),
        BotStatus::Asks => Some(Move::Ask),
        BotStatus::Unread => Some(Move::Cheer),
        // It woke up, or its question was answered.
        BotStatus::Idle if from != BotStatus::Unread => Some(Move::Wake),
        _ => None,
    }
}

/// How stiff the spring is, and how soon it rests: below 1 it swings past its target once.
fn spring_of(part: Part) -> (f64, f64) {
    match part {
        X => (320., 0.6),
        Y => (420., 0.62),
        Wide | Tall => (420., 0.5),
        Roll => (260., 0.5),
        Turn => (170., 0.75),
        Yaw | Pitch => (150., 0.9),
        Eyes | Over => (220., 0.8),
        Big => (300., 0.6),
        Lid => (2600., 1.),
        Bars => (90., 1.),
    }
}
const MIX: (f64, f64) = (210., 0.62);

#[derive(Clone, Copy, Debug, Default)]
struct Spring {
    at: f64,
    speed: f64,
}

impl Spring {
    /// Moves on by `ms`; whether it rests on its goal.
    fn step(&mut self, (stiff, rest): (f64, f64), goal: f64, enough: f64, ms: f64) -> bool {
        let damp = 2. * rest * stiff.sqrt();
        let mut left = ms / 1000.;
        while left > 1e-6 {
            let dt = left.min(1. / 240.);
            self.speed += (stiff * (goal - self.at) - damp * self.speed) * dt;
            self.at += self.speed * dt;
            left -= 1. / 240.;
        }
        let rests = (goal - self.at).abs() < enough && self.speed.abs() < enough * 20.;
        if rests {
            *self = Spring { at: goal, speed: 0. };
        }
        rests
    }
}

const EYE_ANGLE: f64 = 20.;
const BALL: f64 = 8.2;
/// In flight the ball is the head of the mark alone.
const SMALL_BALL: f64 = 6.4;

/// A move of the plane: `x' = a x + c y + e`, `y' = b x + d y + f`, as SVG's `matrix(a b c d e f)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine([f64; 6]);

impl std::fmt::Display for Affine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "matrix({:?})", self.0)
    }
}

impl Affine {
    pub fn translate(x: f64, y: f64) -> Affine {
        Affine([1., 0., 0., 1., x, y])
    }

    pub fn scale(x: f64, y: f64) -> Affine {
        Affine([x, 0., 0., y, 0., 0.])
    }

    /// Around the point, in degrees.
    pub fn rotate(degrees: f64, x: f64, y: f64) -> Affine {
        let (sin, cos) = (degrees * PI / 180.).sin_cos();
        Affine::translate(x, y).then(Affine([cos, sin, -sin, cos, 0., 0.])).then(Affine::translate(-x, -y))
    }

    /// This move of what `inner` moved first, as two transforms in a row in SVG.
    pub fn then(self, inner: Affine) -> Affine {
        let ([a, b, c, d, e, f], [g, h, i, j, k, l]) = (self.0, inner.0);
        Affine([a * g + c * h, b * g + d * h, a * i + c * j, b * i + d * j, a * k + c * l + e, b * k + d * l + f])
    }

    pub fn of(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Eye {
    /// Within the figure.
    pub place: Affine,
    pub shown: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub y: f64,
    pub opacity: f64,
}

/// Everything a frame draws.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub rays: Body,
    pub eyes: Eyes,
    /// Of all of it, and within that of the body and the bars.
    pub figure: Affine,
    pub turn: Affine,
    pub sides: [Eye; 2],
    pub bars: [Bar; 3],
}

/// The frame of a look and, for a bot that works, of its clock in seconds.
pub fn drawing(look: &Look, clock: f64) -> Frame {
    let pose = &look.pose;
    let flies = pose.get(Bars).clamp(0., 1.);
    let y = pose.get(Y) + flies * 0.45 * (clock * 7.).sin();
    let roll = pose.get(Roll) + flies * 2.5 * (clock * 2.3).sin();
    // It reads: slowly to one side and quicker back. Every few lines the eyes go once around.
    let (line, lap) = ((clock / 1.7).fract(), (clock / 6.8).fract());
    let round = if lap > 0.88 { (1. - ((lap - 0.88) / 0.12 * PI).cos()) / 2. * 360. } else { 0. };
    let yaw = pose.get(Yaw) + flies * ((if line < 0.75 { line / 0.75 } else { (1. - line) / 0.25 }) * 40. - 14. + round);
    let pitch = pose.get(Pitch).to_radians();
    let ball = BALL + (SMALL_BALL - BALL) * flies;
    let eye = |side: f64| {
        let angle = (yaw + side * EYE_ANGLE).to_radians();
        let facing = angle.cos();
        let x = MIDDLE + pose.get(Over) + ball * angle.sin() * pitch.cos();
        let at = pose.get(Eyes) - ball * pitch.sin();
        let lean = if look.eyes == self::Eyes::Sad { side * 24. } else { 0. };
        let size = Affine::scale(facing.max(0.) * pose.get(Big), pose.get(Lid).clamp(0.12, 1.15) * pose.get(Big));
        Eye { place: Affine::translate(x, at).then(size).then(Affine::rotate(lean, 0., 0.)), shown: facing > 0.08 }
    };
    // The bars leave the head, fall behind it and fade, as they do in the mark.
    let bar = |index: usize| {
        let fall = (clock * 1.15 + index as f64 / 3. + 0.08).fract();
        Bar { y: 14.4 + fall * 8.6, opacity: flies * 0.85 * (1. - fall) * (fall * 8. + 0.4).min(1.) }
    };
    // Squashed on its feet, leaned about its middle.
    let squash = Affine::translate(12., 22.).then(Affine::scale(pose.get(Wide), pose.get(Tall))).then(Affine::translate(-12., -22.));
    Frame {
        rays: look.body,
        eyes: look.eyes,
        figure: Affine::translate(pose.get(X), y).then(Affine::rotate(roll, 12., 14.)).then(squash),
        turn: Affine::rotate(pose.get(Turn), 12., 12.),
        sides: [eye(-1.), eye(1.)],
        bars: std::array::from_fn(bar),
    }
}

/// One figure that lives by what its bot does.
pub struct Actor {
    pub status: BotStatus,
    pub asleep: bool,
    pub avatar: u32,
    /// Its springs are at rest; a bot that works goes on by its clock.
    pub rests: bool,
    look: Look,
    springs: [Spring; PARTS.len()],
    from: Body,
    mix: Spring,
    eyes: Eyes,
    /// The keys still to come, the next one last.
    keys: Vec<Key>,
    by: &'static [(Part, f64)],
    /// Where the pointer has the eyes, over where the pose has them.
    gaze: Option<(f64, f64)>,
    turns: f64,
    /// Seconds of work, from a start of its own, so that no two bots move as one.
    clock: f64,
    time: f64,
}

impl Actor {
    pub fn new(avatar: u32, status: BotStatus, asleep: bool, clock: f64) -> Actor {
        let look = pose_of(avatar, status, asleep);
        let mut actor = Actor {
            status,
            asleep,
            avatar,
            rests: true,
            springs: Default::default(),
            from: look.body,
            mix: Spring::default(),
            eyes: look.eyes,
            look,
            keys: Vec::new(),
            by: &[],
            gaze: None,
            turns: 0.,
            clock,
            time: 0.,
        };
        actor.settle();
        actor
    }

    /// Takes the pose at once.
    pub fn settle(&mut self) {
        (self.keys, self.by, self.gaze, self.turns, self.rests) = (Vec::new(), &[], None, 0., true);
        self.springs = PARTS.map(|part| Spring { at: self.look.pose.get(part), speed: 0. });
        self.mix = Spring { at: 1., speed: 0. };
        self.eyes = self.look.eyes;
    }

    /// Goes over to what its bot does now; at once with `still`.
    pub fn become_now(&mut self, avatar: u32, status: BotStatus, asleep: bool, still: bool) {
        if (self.avatar, self.status, self.asleep) == (avatar, status, asleep) {
            return;
        }
        let change = change_move(self.status, status);
        (self.from, self.mix) = (self.rays(), Spring::default());
        (self.avatar, self.status, self.asleep) = (avatar, status, asleep);
        self.look = pose_of(avatar, status, asleep);
        self.gaze = None;
        if still {
            self.settle();
            return;
        }
        if let Some(change) = change {
            self.play(change);
        }
        self.rests = false;
    }

    pub fn play(&mut self, play: Move) {
        self.keys = play.keys().iter().rev().map(|(at, by)| (self.time + at, *by)).collect();
        self.turns += play.turns();
        self.by = &[];
        self.rests = false;
    }

    /// The pointer has its eyes.
    pub fn led(&self) -> bool {
        self.gaze.is_some()
    }

    /// Has the eyes follow a point this far from the figure's middle; None lets them go home. Whether it moves for it.
    pub fn follow(&mut self, point: Option<(f64, f64)>) -> bool {
        let free = matches!(self.status, BotStatus::Idle | BotStatus::Unread | BotStatus::Asks) && !self.asleep;
        // Turned further the farther the pointer is, up to where both eyes still show.
        let bend = |length: f64, most: f64| most * length / (length.abs() + 60.);
        let gaze = point.filter(|_| free).map(|(dx, dy)| (bend(dx, 52.), bend(-dy, 30.)));
        if gaze == self.gaze {
            return false;
        }
        (self.gaze, self.rests) = (gaze, false);
        true
    }

    fn rays(&self) -> Body {
        if self.mix.at == 1. {
            return self.look.body;
        }
        std::array::from_fn::<_, RAYS, _>(|index| (self.from[index] + (self.look.body[index] - self.from[index]) * self.mix.at).max(1.))
    }

    /// Moves on by `ms`.
    pub fn step(&mut self, ms: f64) {
        self.time += ms;
        while self.keys.last().is_some_and(|(at, _)| *at <= self.time) {
            self.by = self.keys.pop().map_or(&[], |(_, by)| by);
        }
        // Other eyes come in behind a blink.
        if self.eyes != self.look.eyes && self.springs[Lid as usize].at < 0.25 {
            self.eyes = self.look.eyes;
        }
        let mut rests = self.keys.is_empty();
        for part in PARTS {
            let by = self.by.iter().find(|(one, _)| *one == part).map_or(0., |(_, by)| *by);
            let mut goal = self.look.pose.get(part) + by;
            match (part, self.gaze) {
                (Yaw, Some((yaw, _))) => goal = yaw,
                (Pitch, Some((_, pitch))) => goal = pitch,
                _ => {}
            }
            if part == Yaw {
                goal += self.turns * 360.;
            }
            if part == Lid && self.eyes != self.look.eyes {
                goal = 0.;
            }
            let enough = if matches!(part, Yaw | Pitch | Roll | Turn) { 0.2 } else { 0.004 };
            rests &= self.springs[part as usize].step(spring_of(part), goal, enough, ms);
        }
        rests &= self.mix.step(MIX, 1., 0.004, ms);
        if rests && self.turns != 0. {
            self.springs[Yaw as usize].at -= self.turns * 360.;
            self.turns = 0.;
        }
        if self.status == BotStatus::Working {
            self.clock += ms / 1000.;
        }
        self.rests = rests;
    }

    pub fn frame(&self) -> Frame {
        let pose = Pose(std::array::from_fn(|index| self.springs[index].at));
        drawing(&Look { body: self.rays(), eyes: self.eyes, pose }, self.clock)
    }
}

#[cfg(test)]
mod tests {
    use super::super::figures::{Drawing, FigureColor, avatar_of};
    use super::*;

    fn cat() -> u32 {
        avatar_of(Drawing::Cat, FigureColor::Teal)
    }

    #[test]
    fn a_figure_has_its_own_body_until_its_bot_works_asks_or_fails() {
        let body = |status, asleep| pose_of(cat(), status, asleep).body;
        for status in [BotStatus::Idle, BotStatus::Unread, BotStatus::Paused] {
            assert_eq!(body(status, false), *Drawing::Cat.body());
        }
        assert_eq!(body(BotStatus::Working, false), POSES.mark);
        assert_eq!(body(BotStatus::Asks, false), POSES.bubble);
        assert_eq!(body(BotStatus::Failed, false), POSES.puddle);
        assert_eq!(body(BotStatus::Asks, true), POSES.bubble, "a paused bot still asks");
        assert_eq!(pose_of(cat(), BotStatus::Idle, true).eyes, self::Eyes::Shut);
        assert_eq!(pose_of(cat(), BotStatus::Unread, false).eyes, self::Eyes::Joy);
    }

    #[test]
    fn at_rest_a_figure_moves_by_its_status_and_a_working_one_has_its_own_motion() {
        assert_eq!(resting_move(BotStatus::Working, false, 0.), None);
        assert_eq!(resting_move(BotStatus::Asks, true, 0.), Some(Move::Ask));
        assert_eq!(resting_move(BotStatus::Paused, true, 0.9), Some(Move::Breathe), "closed eyes neither blink nor look");
        assert_eq!(resting_move(BotStatus::Idle, true, 0.9), Some(Move::Breathe));
        let mut idle: Vec<Move> = (0..50).filter_map(|index| resting_move(BotStatus::Idle, false, f64::from(index) / 49.)).collect();
        idle.dedup();
        assert_eq!(idle, [Move::Blink, Move::BlinkTwice, Move::LookLeft, Move::LookUp, Move::Tilt, Move::Stretch]);
    }

    #[test]
    fn a_figure_answers_a_change_once_and_nothing_when_a_result_was_read() {
        use BotStatus::*;
        for (from, to, answer) in [
            (Idle, Idle, None),
            (Unread, Idle, None),
            (Idle, Working, Some(Move::Launch)),
            (Working, Unread, Some(Move::Cheer)),
            (Working, Failed, Some(Move::Shake)),
            (Working, Asks, Some(Move::Ask)),
            (Paused, Idle, Some(Move::Wake)),
        ] {
            assert_eq!(change_move(from, to), answer, "{from:?} to {to:?}");
        }
    }

    #[test]
    fn the_keys_of_a_move_are_in_order_and_the_last_leaves_the_pose_as_it_was() {
        use Move::*;
        for one in [Blink, BlinkTwice, LookLeft, LookUp, Tilt, Stretch, Breathe, Perk, Ask, Launch, Cheer, Catch, Shake, Wake] {
            assert!(one.keys().is_sorted_by_key(|(at, _)| *at), "{one:?}");
            assert!(one.keys().last().unwrap().1.is_empty(), "{one:?}");
        }
    }

    #[test]
    fn the_eyes_narrow_towards_the_edge_and_only_a_bot_at_work_shows_the_marks_bars() {
        let look = pose_of(cat(), BotStatus::Idle, false);
        let eyes = |yaw| drawing(&Look { pose: look.pose.with(&[(Yaw, yaw)]), ..look.clone() }, 0.).sides.map(|eye| eye.shown);
        assert_eq!([0., 90., 180.].map(eyes), [[true, true], [true, false], [false, false]]);
        let bars = |status| drawing(&pose_of(cat(), status, false), 0.).bars.iter().filter(|bar| bar.opacity > 0.).count();
        assert_eq!([BotStatus::Idle, BotStatus::Working].map(bars), [0, 3]);
    }

    #[test]
    fn a_change_flows_over_and_comes_to_rest_in_the_new_pose() {
        let mut actor = Actor::new(cat(), BotStatus::Working, false, 0.);
        actor.become_now(cat(), BotStatus::Unread, false, false);
        assert!(!actor.rests);
        actor.step(16.);
        let between = actor.frame().rays;
        assert!(between != POSES.mark && between != *Drawing::Cat.body());
        for _ in 0..400 {
            actor.step(16.);
        }
        assert!(actor.rests);
        assert_eq!(actor.frame(), drawing(&pose_of(cat(), BotStatus::Unread, false), actor.clock), "the eyes that went around stand where they began");
        actor.become_now(cat(), BotStatus::Failed, false, true);
        assert!(actor.rests, "with reduced motion it takes its pose at once");
    }
}
