use core::num::NonZeroU8;

use heapless::VecView;
use pixel8::{
    physics::{Bounds, Member, MemberId, Velocity},
    plume::Explosion,
    Button, Context, Graphics, SfxId, SpriteId, SCREEN_HEIGHT, SCREEN_WIDTH,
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
    main_rotor: Rotor,
    tail_rotor: Rotor,
    last_bullet: f32,
    alive: bool,
    /// Where she last drew, cached the moment she dies. Dead, her seat is retired — nothing meets
    /// her wreck — but an aircraft still chases wherever she went down, and that is read off here
    /// rather than off a seat that no longer exists.
    last_pos: (i16, i16),
    backflip_state: Option<BackflipState>,
}

impl TheLady {
    /// The lady as the cart ships: everything about her settled except where she stands, which is
    /// the world's and needs a seat. A constant, so she can sit in the cart's opening state as
    /// written rather than built.
    pub const fn waiting() -> Self {
        Self {
            member: MemberId::NOBODY,
            main_rotor: Rotor::new(MAIN_ROTOR_OFFSET, MAIN_ROTOR_LENGTH),
            tail_rotor: Rotor::new(TAIL_ROTOR_OFFSET, TAIL_ROTOR_LENGTH),
            last_bullet: 0.0,
            alive: true,
            last_pos: (0, 0),
            backflip_state: None,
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
            main_rotor: Rotor::new(MAIN_ROTOR_OFFSET, MAIN_ROTOR_LENGTH),
            tail_rotor: Rotor::new(TAIL_ROTOR_OFFSET, TAIL_ROTOR_LENGTH),
            last_bullet: 0.0,
            alive: true,
            last_pos: (0, 0),
            backflip_state: None,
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

        self.main_rotor.draw(gfx);
        self.tail_rotor.draw(gfx);
    }

    fn move_it(&mut self, ctx: &mut Context, world: &mut Sky) {
        let buttons = ctx.buttons_down();

        if buttons.contains(Button::Left | Button::Right) {
            self.back_flip(ctx, world);
        }

        let mut lady = world.member_mut(self.member);
        let mut velocity = Velocity::default();
        // An axis at a time, and each of them only while there is screen left on that side, so a
        // diagonal held into an edge carries on along it.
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

        lady.set_velocity(velocity);
    }

    pub fn back_flip(&mut self, ctx: &mut Context, world: &mut Sky) {
        let mut lady = world.member_mut(self.member);
        lady.set_sprite(Some(SPRITE_ID_TURN));
        self.backflip_state = Some(BackflipState::Turned);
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

        // A ram or a shot; either is the end of her, and she asks after nothing else.
        if lady.contacts().touches(AIRCRAFT | ENEMY_SHOT) {
            self.last_pos = pos;
            self.destroy(ctx, world, explosions);
            ctx.sfx(DESTROY_SFX);
        }

        self.main_rotor.update(pos.into());
        self.tail_rotor.update(pos.into());
    }
}

#[derive(Debug)]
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

const DESTROY_SFX: SfxId = SfxId::new(1).unwrap();
