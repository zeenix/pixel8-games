use core::{
    f32::consts::{FRAC_PI_4, TAU},
    num::NonZeroU8,
};

use heapless::VecView;
use libm::{cosf, sinf};
use pixel8::{
    physics::{Bounds, Member, MemberId, Velocity},
    plume::Explosion,
    Button, Context, Graphics, SfxId, SpriteId,
};

use crate::{
    common::{Position, AIRCRAFT, ENEMY_SHOT},
    entity::{self, Entity},
    rotor::Rotor,
    shooter::{BulletProps, Shooter},
    CartState, Scene, Sky,
};

#[derive(Debug)]
pub struct TheLady {
    /// Her seat: where she is, how fast, and what her last step ran into — an aircraft, or a shot
    /// of theirs. The world writes it and `react` reads it, in the same update.
    member: MemberId,
    /// `None` while she is upside-down. Her body hides the rotor then.
    main_rotor: Option<Rotor>,
    tail_rotor: Rotor,
    last_bullet: f32,
    alive: bool,
    /// Where she last drew, cached the moment she dies. Dead, her seat is retired — nothing meets
    /// her wreck — but an aircraft still chases wherever she went down, and that is read off here
    /// rather than off a seat that no longer exists.
    last_pos: (i16, i16),
    /// The state of her backflip. `None` in level flight.
    backflip_state: Option<BackflipState>,
    /// The number of updates until `backflip_state` can change.
    backflip_timer: u8,
    /// Where she would be without the circle of her backflip. The backflip ends there. Level flight
    /// does not use this field.
    level_pos: (f32, f32),
}

impl TheLady {
    /// The lady as the cart ships: everything about her settled except where she stands, which is
    /// the world's and needs a seat. A constant, so she can sit in the cart's opening state as
    /// written rather than built.
    pub const fn waiting() -> Self {
        Self {
            member: MemberId::NOBODY,
            main_rotor: Some(Rotor::new(MAIN_ROTOR_OFFSET, MAIN_ROTOR_LENGTH)),
            tail_rotor: Rotor::new(TAIL_ROTOR_OFFSET, TAIL_ROTOR_LENGTH),
            last_bullet: 0.0,
            alive: true,
            last_pos: (0, 0),
            backflip_state: None,
            backflip_timer: 0,
            level_pos: (0.0, 0.0),
        }
    }

    /// Seats her in `world`, at boot and at the start of every run after.
    pub fn new(world: &mut Sky) -> Self {
        let member = Member::builder(
            STARTING_POSITION.x as f32,
            STARTING_POSITION.y as f32,
            WIDTH,
            HEIGHT,
        )
        // The cell she is drawn from, whose `LADY` flag is what an aircraft hunting her — and
        // every shot aimed at her — is told it met.
        .wearing(SPRITE_ID)
        // A ram or a shot, which is the whole of what can end her — the same pair `react` asks
        // about. Our own shots stream past her every update and are none of her business.
        .heeding(AIRCRAFT | ENEMY_SHOT)
        .confined_to(Bounds::screen())
        .enlist(world)
        .expect("a seat for the lady");

        Self {
            member,
            main_rotor: Some(Rotor::new(MAIN_ROTOR_OFFSET, MAIN_ROTOR_LENGTH)),
            tail_rotor: Rotor::new(TAIL_ROTOR_OFFSET, TAIL_ROTOR_LENGTH),
            last_bullet: 0.0,
            alive: true,
            last_pos: (0, 0),
            backflip_state: None,
            backflip_timer: 0,
            level_pos: (0.0, 0.0),
        }
    }

    /// Where she draws: her seat's, while she is in the cast, and the position she died at once
    /// she has been retired out of it.
    pub fn draw_pos(&self, world: &Sky) -> (i16, i16) {
        if self.alive {
            world.member(self.member).draw_pos()
        } else {
            self.last_pos
        }
    }

    /// Her rotors, drawn over wherever the world drew her — while she is alive to have any.
    pub fn draw_rotors(&self, gfx: &mut Graphics) {
        if !self.alive {
            return;
        }

        if let Some(main_rotor) = &self.main_rotor {
            main_rotor.draw(gfx);
        }
        self.tail_rotor.draw(gfx);
    }

    /// Starts a backflip when the player holds X, and flies it to its end.
    fn back_flip(&mut self, ctx: &Context, world: &mut Sky) {
        self.backflip_timer = self.backflip_timer.saturating_sub(1);
        if self.backflip_timer > 0 {
            return;
        }

        let state = match self.backflip_state {
            Some(state) => state.next(),
            None if ctx.btn(Button::X) => {
                self.level_pos = world.member(self.member).pos();
                Some(BackflipState::Turned)
            }
            None => return,
        };
        let (pose, duration) = match state {
            Some(state) => (state.pose(), BACKFLIP_STATE_DURATION),
            None => (LEVEL_POSE, BACKFLIP_COOL_DOWN),
        };

        let mut lady = world.member_mut(self.member);
        lady.set_sprite(Some(pose.sprite));
        lady.set_flip(pose.flip_x, pose.flip_y);
        self.main_rotor = pose.main_rotor;
        self.tail_rotor = pose.tail_rotor;
        self.backflip_state = state;
        self.backflip_timer = duration;
    }

    fn move_it(&mut self, ctx: &mut Context, world: &mut Sky) {
        let mut lady = world.member_mut(self.member);
        let buttons = ctx.buttons_down();

        // The world holds her on the screen an axis at a time, so a diagonal held into an edge
        // carries on along it.
        let mut velocity = Velocity::default();
        if buttons.contains(Button::Left) {
            velocity.dx -= SPEED;
        }
        if buttons.contains(Button::Right) {
            velocity.dx += SPEED;
        }
        if buttons.contains(Button::Up) {
            velocity.dy -= SPEED;
        }
        if buttons.contains(Button::Down) {
            velocity.dy += SPEED;
        }

        // A backflip adds a circle to what the player steers. An edge of the screen can flatten the
        // circle, but it does not change where the circle ends.
        if let Some(state) = self.backflip_state {
            self.level_pos.0 += velocity.dx;
            self.level_pos.1 += velocity.dy;
            let (circle_x, circle_y) = state.circle_offset(self.backflip_timer);
            let (x, y) = lady.pos();
            velocity = Velocity::new(
                self.level_pos.0 + circle_x - x,
                self.level_pos.1 + circle_y - y,
            );
        }

        lady.set_velocity(velocity);
    }
}

impl Shooter for TheLady {
    /// The bullet properties.
    fn bullet_props(&self) -> BulletProps {
        BulletProps {
            x_offset: 0.0,
            y_offset: -1.0,
            interval: 0.4,
        }
    }

    fn last_bullet(&self) -> f32 {
        self.last_bullet
    }

    fn reset_last_bullet(&mut self, ctx: &Context) {
        self.last_bullet = ctx.time();
    }

    /// She holds her fire in a backflip, because her gun does not point up the screen then.
    fn can_shoot(&self) -> bool {
        self.alive && self.backflip_state.is_none()
    }
}

impl Entity for TheLady {
    fn entity_type(&self) -> entity::Type {
        entity::Type::Protoganist
    }

    fn member(&self) -> MemberId {
        self.member
    }

    fn alive(&self) -> bool {
        self.alive
    }
    fn alive_mut(&mut self) -> &mut bool {
        &mut self.alive
    }

    fn steer(&mut self, ctx: &mut Context, state: &CartState, world: &mut Sky) {
        if !self.alive {
            return;
        }
        if matches!(state.scene, Scene::Game { .. }) {
            self.back_flip(ctx, world);
            self.move_it(ctx, world);
        } else {
            // Nothing to fly her with between games; she holds her hover.
            world
                .member_mut(self.member)
                .set_velocity(Velocity::default());
        }
    }

    fn react(&mut self, ctx: &mut Context, world: &mut Sky, explosions: &mut VecView<Explosion>) {
        if !self.alive {
            return;
        }

        // Read before `destroy` can retire the seat, so the rotors still have somewhere to draw
        // themselves from on the update she dies, and so a dead lady's last position survives the
        // retiring for `draw_pos` to hand back afterwards.
        let lady = world.member(self.member);
        let pos = lady.draw_pos();

        // A ram or a shot; either is the end of her, and she asks after nothing else. Neither can
        // hurt her in a backflip.
        if self.backflip_state.is_none() && lady.contacts().touches(AIRCRAFT | ENEMY_SHOT) {
            self.last_pos = pos;
            self.destroy(ctx, world, explosions);
            ctx.sfx(DESTROY_SFX);
        }

        if let Some(main_rotor) = &mut self.main_rotor {
            main_rotor.update(pos.into());
        }
        self.tail_rotor.update(pos.into());
    }
}

/// The states of a backflip, in the order she flies them.
#[derive(Clone, Copy, Debug)]
enum BackflipState {
    /// 1. Turned towards top-right, port side up.
    Turned,
    /// 2. Turned and flipped upside-down.
    TurnedFlipped,
    /// 3. Backflipped.
    Backflipped,
    /// 4. Turned towards bottom-left, still flipped.
    TurnedBackFlipped,
    /// 5. Turned back, starboard side up.
    TurnedBack,
}

impl BackflipState {
    /// The state that follows this one. `None` is the end of the backflip.
    fn next(self) -> Option<Self> {
        match self {
            Self::Turned => Some(Self::TurnedFlipped),
            Self::TurnedFlipped => Some(Self::Backflipped),
            Self::Backflipped => Some(Self::TurnedBackFlipped),
            Self::TurnedBackFlipped => Some(Self::TurnedBack),
            Self::TurnedBack => None,
        }
    }

    /// Where the circle of the backflip takes her, relative to its start.
    ///
    /// `timer` is the number of updates until the next state. The circle starts at its leftmost
    /// point and goes clockwise: right-up, down and left-up.
    fn circle_offset(self, timer: u8) -> (f32, f32) {
        // The updates since the start of the backflip, this one included.
        let flown = (self as u8 + 1) * BACKFLIP_STATE_DURATION + 1 - timer;
        let angle = TAU * flown as f32 / BACKFLIP_DURATION as f32;

        (
            BACKFLIP_RADIUS * (1.0 - cosf(angle)),
            -BACKFLIP_RADIUS * sinf(angle),
        )
    }

    /// How she looks in this state.
    fn pose(self) -> Pose {
        match self {
            Self::Turned => Pose {
                sprite: SPRITE_ID_TURN,
                flip_x: false,
                flip_y: false,
                main_rotor: Some(Rotor::sideways(
                    Position { x: 5, y: 5 },
                    MAIN_ROTOR_LENGTH,
                    -FRAC_PI_4,
                )),
                tail_rotor: Rotor::new(Position { x: 0, y: 7 }, TAIL_ROTOR_LENGTH),
            },
            Self::TurnedFlipped => Pose {
                sprite: SPRITE_ID_TURN_FLIPPED,
                flip_x: false,
                flip_y: false,
                main_rotor: None,
                tail_rotor: Rotor::new(Position { x: 0, y: 7 }, TAIL_ROTOR_LENGTH),
            },
            Self::Backflipped => Pose {
                sprite: SPRITE_ID_BACK_FLIPPED,
                flip_x: false,
                flip_y: false,
                main_rotor: None,
                tail_rotor: Rotor::new(Position { x: 4, y: 0 }, TAIL_ROTOR_LENGTH),
            },
            // `TurnedFlipped`, rotated by 180 degrees.
            Self::TurnedBackFlipped => Pose {
                sprite: SPRITE_ID_TURN_FLIPPED,
                flip_x: true,
                flip_y: true,
                main_rotor: None,
                tail_rotor: Rotor::new(Position { x: 7, y: 0 }, TAIL_ROTOR_LENGTH),
            },
            // The mirror image of `Turned`. It shows her other side.
            Self::TurnedBack => Pose {
                sprite: SPRITE_ID_TURN,
                flip_x: true,
                flip_y: false,
                main_rotor: Some(Rotor::sideways(
                    Position { x: 2, y: 5 },
                    MAIN_ROTOR_LENGTH,
                    FRAC_PI_4,
                )),
                tail_rotor: Rotor::new(Position { x: 7, y: 7 }, TAIL_ROTOR_LENGTH),
            },
        }
    }
}

/// The cell she wears, and the rotors that go with it.
struct Pose {
    sprite: SpriteId,
    flip_x: bool,
    flip_y: bool,
    main_rotor: Option<Rotor>,
    tail_rotor: Rotor,
}

/// How she looks in level flight.
const LEVEL_POSE: Pose = Pose {
    sprite: SPRITE_ID,
    flip_x: false,
    flip_y: false,
    main_rotor: Some(Rotor::new(MAIN_ROTOR_OFFSET, MAIN_ROTOR_LENGTH)),
    tail_rotor: Rotor::new(TAIL_ROTOR_OFFSET, TAIL_ROTOR_LENGTH),
};

const SPRITE_ID: SpriteId = SpriteId(1);
const SPRITE_ID_TURN: SpriteId = SpriteId(2);
const SPRITE_ID_TURN_FLIPPED: SpriteId = SpriteId(3);
const SPRITE_ID_BACK_FLIPPED: SpriteId = SpriteId(4);

const WIDTH: u16 = 8;
const HEIGHT: u16 = 8;

const MAIN_ROTOR_OFFSET: Position = Position { x: 4, y: 3 };
const MAIN_ROTOR_LENGTH: NonZeroU8 = NonZeroU8::new(3).unwrap();
const TAIL_ROTOR_OFFSET: Position = Position { x: 4, y: 7 };
const TAIL_ROTOR_LENGTH: NonZeroU8 = NonZeroU8::new(2).unwrap();

const STARTING_POSITION: Position = Position { x: 63, y: 111 };
const SPEED: f32 = 0.7;

/// The number of updates that each state of the backflip lasts: a tenth of a second.
const BACKFLIP_STATE_DURATION: u8 = 6;
/// The number of updates that all five states last together.
const BACKFLIP_DURATION: u8 = 5 * BACKFLIP_STATE_DURATION;
/// The radius of the circle that she flies in a backflip, in pixels.
const BACKFLIP_RADIUS: f32 = 8.0;
/// The number of updates from the end of a backflip until she can start the next one: a second.
const BACKFLIP_COOL_DOWN: u8 = 60;

const DESTROY_SFX: SfxId = SfxId::new(1).unwrap();
