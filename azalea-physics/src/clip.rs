use std::{borrow::Cow, collections::HashSet};

use azalea_block::{
    BlockState,
    fluid_state::{FluidKind, FluidState},
};
use azalea_core::{
    aabb::Aabb,
    direction::{Axis, Direction},
    hit_result::BlockHitResult,
    math::{self, EPSILON, lerp},
    position::{BlockPos, Vec3},
};
use azalea_registry::{builtin::BlockKind, tags};
use azalea_world::ChunkStorage;

use crate::collision::{BlockWithShape, EMPTY_SHAPE, VoxelShape};

#[derive(Clone, Debug)]
pub struct ClipContext {
    pub from: Vec3,
    pub to: Vec3,
    pub block_shape_type: BlockShapeType,
    pub fluid_pick_type: FluidPickType,
    // pub collision_context: EntityCollisionContext,
}
impl ClipContext {
    /// Get the shape of given block, using the type of shape set in
    /// [`Self::block_shape_type`].
    pub fn block_shape(&self, block_state: BlockState, pos: BlockPos) -> Cow<'static, VoxelShape> {
        // minecraft passes in the world and blockpos to this function but it's
        // not actually necessary. it is for fluid_shape though
        match self.block_shape_type {
            BlockShapeType::Collider => block_state.collision_shape(pos),
            BlockShapeType::Outline => block_state.outline_shape(pos),
            BlockShapeType::Visual => block_state.collision_shape(pos),
            BlockShapeType::FallDamageResetting => {
                if tags::blocks::FALL_DAMAGE_RESETTING.contains(&BlockKind::from(block_state)) {
                    block_state.collision_shape(pos)
                } else {
                    Cow::Borrowed(&EMPTY_SHAPE)
                }
            }
        }
    }

    pub fn fluid_shape(
        &self,
        fluid_state: FluidState,
        world: &ChunkStorage,
        pos: BlockPos,
    ) -> &VoxelShape {
        if self.fluid_pick_type.can_pick(&fluid_state) {
            crate::collision::fluid_shape(&fluid_state, world, pos)
        } else {
            &EMPTY_SHAPE
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum BlockShapeType {
    /// The shape that's used for collision.
    Collider,
    /// The block outline that renders when your cursor is over a block.
    Outline,
    /// Used by entities when considering their line of sight.
    ///
    /// TODO: visual block shape isn't implemented (it'll just return the
    /// collider shape), that's correct for most blocks though
    Visual,
    FallDamageResetting,
}
#[derive(Clone, Copy, Debug)]
pub enum FluidPickType {
    None,
    SourceOnly,
    Any,
    Water,
}
impl FluidPickType {
    pub fn can_pick(&self, fluid_state: &FluidState) -> bool {
        match self {
            Self::None => false,
            Self::SourceOnly => fluid_state.amount == 8 && !fluid_state.falling,
            Self::Any => fluid_state.kind != FluidKind::Empty,
            Self::Water => fluid_state.kind == FluidKind::Water,
        }
    }
}

pub fn clip(chunk_storage: &ChunkStorage, context: ClipContext) -> BlockHitResult {
    traverse_blocks(
        context.from,
        context.to,
        context,
        |ctx, block_pos| {
            let block_state = chunk_storage.get_block_state(block_pos).unwrap_or_default();
            let fluid_state = FluidState::from(block_state);

            let block_shape = ctx.block_shape(block_state, block_pos);
            let interaction_clip = clip_with_interaction_override(
                ctx.from,
                ctx.to,
                block_pos,
                &block_shape,
                block_state,
            );
            let fluid_shape = ctx.fluid_shape(fluid_state, chunk_storage, block_pos);
            let fluid_clip = fluid_shape.clip(ctx.from, ctx.to, block_pos);

            let distance_to_interaction = interaction_clip
                .as_ref()
                .map(|hit| ctx.from.distance_squared_to(hit.location))
                .unwrap_or(f64::MAX);
            let distance_to_fluid = fluid_clip
                .as_ref()
                .map(|hit| ctx.from.distance_squared_to(hit.location))
                .unwrap_or(f64::MAX);

            if distance_to_interaction <= distance_to_fluid {
                interaction_clip
            } else {
                fluid_clip
            }
        },
        |context| {
            let vec = context.from - context.to;
            BlockHitResult::miss(context.to, Direction::nearest(vec))
        },
    )
}

fn clip_with_interaction_override(
    from: Vec3,
    to: Vec3,
    block_pos: BlockPos,
    block_shape: &VoxelShape,
    _block_state: BlockState,
) -> Option<BlockHitResult> {
    let block_hit_result = block_shape.clip(from, to, block_pos);

    if let Some(block_hit_result) = block_hit_result {
        // TODO: minecraft calls .getInteractionShape here
        // getInteractionShape is empty for almost every shape except cauldons,
        // compostors, hoppers, and scaffolding.
        let interaction_shape = &*EMPTY_SHAPE;
        let interaction_hit_result = interaction_shape.clip(from, to, block_pos);
        if let Some(interaction_hit_result) = interaction_hit_result
            && interaction_hit_result.location.distance_squared_to(from)
                < block_hit_result.location.distance_squared_to(from)
        {
            return Some(block_hit_result.with_direction(interaction_hit_result.direction));
        }

        Some(block_hit_result)
    } else {
        None
    }
}

pub fn traverse_blocks<C, T>(
    from: Vec3,
    to: Vec3,
    context: C,
    get_hit_result: impl Fn(&C, BlockPos) -> Option<T>,
    get_miss_result: impl Fn(&C) -> T,
) -> T {
    if from == to {
        return get_miss_result(&context);
    }

    let right_after_end = Vec3 {
        x: lerp(-EPSILON, to.x, from.x),
        y: lerp(-EPSILON, to.y, from.y),
        z: lerp(-EPSILON, to.z, from.z),
    };

    let right_before_start = Vec3 {
        x: lerp(-EPSILON, from.x, to.x),
        y: lerp(-EPSILON, from.y, to.y),
        z: lerp(-EPSILON, from.z, to.z),
    };

    let mut current_block = BlockPos::from(right_before_start);
    if let Some(data) = get_hit_result(&context, current_block) {
        return data;
    }

    let vec = right_after_end - right_before_start;

    let vec_sign = Vec3 {
        x: math::sign(vec.x),
        y: math::sign(vec.y),
        z: math::sign(vec.z),
    };

    #[rustfmt::skip]
    let percentage_step = Vec3 {
        x: if vec_sign.x == 0. { f64::MAX } else { vec_sign.x / vec.x },
        y: if vec_sign.y == 0. { f64::MAX } else { vec_sign.y / vec.y },
        z: if vec_sign.z == 0. { f64::MAX } else { vec_sign.z / vec.z },
    };

    let mut percentage = Vec3 {
        x: percentage_step.x
            * if vec_sign.x > 0. {
                1. - math::fract(right_before_start.x)
            } else {
                math::fract(right_before_start.x)
            },
        y: percentage_step.y
            * if vec_sign.y > 0. {
                1. - math::fract(right_before_start.y)
            } else {
                math::fract(right_before_start.y)
            },
        z: percentage_step.z
            * if vec_sign.z > 0. {
                1. - math::fract(right_before_start.z)
            } else {
                math::fract(right_before_start.z)
            },
    };

    loop {
        if percentage.x > 1. && percentage.y > 1. && percentage.z > 1. {
            return get_miss_result(&context);
        }

        if percentage.x < percentage.y {
            if percentage.x < percentage.z {
                current_block.x += vec_sign.x as i32;
                percentage.x += percentage_step.x;
            } else {
                current_block.z += vec_sign.z as i32;
                percentage.z += percentage_step.z;
            }
        } else if percentage.y < percentage.z {
            current_block.y += vec_sign.y as i32;
            percentage.y += percentage_step.y;
        } else {
            current_block.z += vec_sign.z as i32;
            percentage.z += percentage_step.z;
        }

        if let Some(data) = get_hit_result(&context, current_block) {
            return data;
        }
    }
}

/// The blocks a body touches on its way from `from` to `to`, where its box is
/// `aabb`, each once and in the order vanilla's
/// `BlockGetter.forEachBlockIntersectedBetween` visits them: those at the
/// start, those on the way and those at the end.
pub fn box_traverse_blocks(from: Vec3, to: Vec3, aabb: &Aabb) -> Vec<BlockPos> {
    let travel = to - from;
    if travel.length_squared() < 1.0e-5_f64.powi(2) {
        return BlockPos::between_closed_aabb(aabb);
    }

    let mut blocks =
        BlockPos::between_corners_in_direction_aabb(&aabb.move_relative(travel * -1.), travel);
    blocks.extend(collisions_along_travel(travel, aabb));
    blocks.extend(BlockPos::between_corners_in_direction_aabb(aabb, travel));

    let mut visited = HashSet::new();
    blocks.retain(|block| visited.insert(*block));
    blocks
}

/// The blocks a box that ends at `aabb` comes to touch on its way there, in
/// order, followed along the corner that reaches them first. Stops after 16
/// blocks of the corner's way.
fn collisions_along_travel(travel: Vec3, aabb: &Aabb) -> Vec<BlockPos> {
    let mut collisions = Vec::new();
    let size = Vec3::new(
        aabb.get_size(Axis::X),
        aabb.get_size(Axis::Y),
        aabb.get_size(Axis::Z),
    );
    let corner = furthest_corner(travel);
    let to = aabb.get_center()
        + Vec3::new(
            size.x * 0.5 * corner.x,
            size.y * 0.5 * corner.y,
            size.z * 0.5 * corner.z,
        );
    let from = to - travel;
    let mut block = BlockPos::from(from);

    let direction_x = math::sign_as_int(travel.x);
    let direction_y = math::sign_as_int(travel.y);
    let direction_z = math::sign_as_int(travel.z);
    let step = |direction: i32, travel: f64| {
        if direction == 0 {
            f64::MAX
        } else {
            direction as f64 / travel
        }
    };
    let step_x = step(direction_x, travel.x);
    let step_y = step(direction_y, travel.y);
    let step_z = step(direction_z, travel.z);
    let first = |direction: i32, from: f64| {
        if direction > 0 {
            1. - math::fract(from)
        } else {
            math::fract(from)
        }
    };
    let mut cur_x = step_x * first(direction_x, from.x);
    let mut cur_y = step_y * first(direction_y, from.y);
    let mut cur_z = step_z * first(direction_z, from.z);
    let mut step_count = 0;

    while (cur_x <= 1. || cur_y <= 1. || cur_z <= 1.) && step_count < 16 {
        if cur_x < cur_y {
            if cur_x < cur_z {
                block.x += direction_x;
                cur_x += step_x;
            } else {
                block.z += direction_z;
                cur_z += step_z;
            }
        } else if cur_y < cur_z {
            block.y += direction_y;
            cur_y += step_y;
        } else {
            block.z += direction_z;
            cur_z += step_z;
        }
        step_count += 1;

        let min = Vec3::new(block.x as f64, block.y as f64, block.z as f64);
        let max = min + Vec3::new(1., 1., 1.);
        let Some(hit) = Aabb::clip_with_from_and_to(min, max, from, to) else {
            continue;
        };
        let opposite = Vec3::new(
            hit.x.clamp(min.x + 1.0e-5, max.x - 1.0e-5) - size.x * corner.x,
            hit.y.clamp(min.y + 1.0e-5, max.y - 1.0e-5) - size.y * corner.y,
            hit.z.clamp(min.z + 1.0e-5, max.z - 1.0e-5) - size.z * corner.z,
        );
        collisions.extend(BlockPos::between_corners_in_direction(
            block,
            BlockPos::from(opposite),
            travel,
        ));
    }
    collisions
}

/// The corner of a box, as a sign along each axis, that vanilla's
/// `BlockGetter.getFurthestCorner` follows for a move in `direction`.
fn furthest_corner(direction: Vec3) -> Vec3 {
    let sign = |value: f64| if value >= 0. { 1. } else { -1. };
    let (x, y, z) = (sign(direction.x), sign(direction.y), sign(direction.z));
    let (dot_x, dot_y, dot_z) = (direction.x.abs(), direction.y.abs(), direction.z.abs());
    if dot_x <= dot_y && dot_x <= dot_z {
        Vec3::new(-x, -z, y)
    } else if dot_y <= dot_z {
        Vec3::new(z, -y, -x)
    } else {
        Vec3::new(-y, x, -z)
    }
}
