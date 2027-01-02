use core::{f32::consts::PI, num::NonZeroU8};

use libm::{cosf, fmodf, sinf};
use pixel8::Color;

use crate::common::Position;

#[derive(Debug)]
pub struct Rotor {
    angle: f32,
    offset: Position,
    length: NonZeroU8,
    view: View,

    // Position of edges.
    edges_pos: (Position, Position),
}

impl Rotor {
    /// A rotor seen from above. Its blades sweep a circle.
    pub const fn new(offset: Position, length: NonZeroU8) -> Self {
        Self::seen_from(View::Above, offset, length)
    }

    /// A rotor seen from the side. Its blades stay on a line at `angle`.
    pub const fn sideways(offset: Position, length: NonZeroU8, angle: f32) -> Self {
        Self::seen_from(View::Side { angle }, offset, length)
    }

    pub fn update(&mut self, aircraft_pos: Position) {
        self.angle = fmodf(self.angle + SPEED as f32, 2.0 * PI);

        let angle = match self.view {
            // FIXME: Do we need this?
            View::Above => self.angle + PI,
            View::Side { angle } => angle,
        };
        let arm_x = (cosf(angle) * self.length.get() as f32) as i16;
        let arm_y = (sinf(angle) * self.length.get() as f32) as i16;
        self.edges_pos = (
            Position {
                x: aircraft_pos.x + arm_x + self.offset.x,
                y: aircraft_pos.y + arm_y + self.offset.y,
            },
            Position {
                x: aircraft_pos.x - arm_x + self.offset.x,
                y: aircraft_pos.y - arm_y + self.offset.y,
            },
        )
    }

    pub fn draw(&self, gfx: &mut pixel8::Graphics) {
        let (Position { x: x0, y: y0 }, Position { x: x1, y: y1 }) = self.edges_pos;

        match self.view {
            View::Above => gfx.line(x0, y0, x1, y1, COLOR),
            View::Side { .. } => {
                // The blades trade places every half turn, and so do their shades. Nothing else
                // shows the rotation from here.
                let (color0, color1) = if self.angle < PI {
                    (COLOR_NEAR, COLOR)
                } else {
                    (COLOR, COLOR_NEAR)
                };
                let (hub_x, hub_y) = ((x0 + x1) / 2, (y0 + y1) / 2);
                gfx.line(x0, y0, hub_x, hub_y, color0);
                gfx.line(hub_x, hub_y, x1, y1, color1);
            }
        }
    }

    const fn seen_from(view: View, offset: Position, length: NonZeroU8) -> Self {
        Self {
            angle: 0.0,
            offset,
            length,
            view,
            edges_pos: (Position { x: 0, y: 0 }, Position { x: 0, y: 0 }),
        }
    }
}

/// Where a rotor is seen from.
#[derive(Debug)]
enum View {
    Above,
    Side {
        /// The angle of the line that the blades stay on.
        angle: f32,
    },
}

const SPEED: u8 = 1;
const COLOR: Color = Color::LAVENDER;
/// The shade of the nearer blade in a side view. The other blade keeps [`COLOR`]: the ground is
/// `DARK_GREY`, so that shade would not show.
const COLOR_NEAR: Color = Color::LIGHT_GREY;
