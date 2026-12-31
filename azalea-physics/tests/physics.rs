use std::sync::Arc;

use azalea_block::{
    BlockState, block_state::BlockStateIntegerRepr, fluid_state::to_or_from_legacy_fluid_level,
    properties::WaterLevel,
};
use azalea_core::{
    entity_id::MinecraftEntityId,
    game_type::GameMode,
    position::{BlockPos, ChunkPos, Vec3},
    registry_holder::RegistryHolder,
    tick::GameTick,
};
use azalea_entity::{EntityBundle, EntityPlugin, HasClientLoaded, LocalEntity, Physics, Position};
use azalea_physics::{PhysicsPlugin, client_movement::ClientMovementState};
use azalea_registry::builtin::{BlockKind, EntityKind};
use azalea_world::{Chunk, PartialWorld, World, WorldName, Worlds};
use bevy_app::App;
use parking_lot::RwLock;
use uuid::Uuid;

/// You need an app to spawn entities in the world and do updates.
fn make_test_app() -> App {
    let mut app = App::new();
    app.add_plugins((PhysicsPlugin, EntityPlugin))
        .init_resource::<Worlds>();
    app
}

pub fn insert_overworld(app: &mut App) -> Arc<RwLock<World>> {
    app.world_mut().resource_mut::<Worlds>().get_or_insert(
        WorldName::new("minecraft:overworld"),
        384,
        -64,
        &RegistryHolder::default(),
    )
}

#[test]
fn test_gravity() {
    let mut app = make_test_app();
    let world_lock = insert_overworld(&mut app);
    let mut partial_world = PartialWorld::default();
    // the entity has to be in a loaded chunk for physics to work
    partial_world.chunks.set(
        &ChunkPos { x: 0, z: 0 },
        Some(Chunk::default()),
        &mut world_lock.write().chunks,
    );

    let entity = app
        .world_mut()
        .spawn((
            EntityBundle::new(
                Uuid::nil(),
                Vec3 {
                    x: 0.,
                    y: 70.,
                    z: 0.,
                },
                EntityKind::Zombie,
                WorldName::new("minecraft:overworld"),
            ),
            MinecraftEntityId(0),
            LocalEntity,
            HasClientLoaded,
        ))
        .id();
    {
        let entity_pos = *app.world_mut().get::<Position>(entity).unwrap();
        // y should start at 70
        assert_eq!(entity_pos.y, 70.);
    }
    app.update();
    app.world_mut().run_schedule(GameTick);
    app.update();
    {
        let entity_pos = *app.world_mut().get::<Position>(entity).unwrap();
        // delta is applied before gravity, so the first tick only sets the
        // delta
        assert_eq!(entity_pos.y, 70.);
        let entity_physics = app.world_mut().get::<Physics>(entity).unwrap();
        assert!(entity_physics.velocity.y < 0.);
    }
    app.world_mut().run_schedule(GameTick);
    app.update();
    {
        let entity_pos = *app.world_mut().get::<Position>(entity).unwrap();
        // the second tick applies the delta to the position, so now it should
        // go down
        assert!(
            entity_pos.y < 70.,
            "Entity y ({}) didn't go down after physics steps",
            entity_pos.y
        );
    }
}
#[test]
fn test_collision() {
    let mut app = make_test_app();
    let world_lock = insert_overworld(&mut app);
    let mut partial_world = PartialWorld::default();

    partial_world.chunks.set(
        &ChunkPos { x: 0, z: 0 },
        Some(Chunk::default()),
        &mut world_lock.write().chunks,
    );
    let entity = app
        .world_mut()
        .spawn((
            EntityBundle::new(
                Uuid::nil(),
                Vec3 {
                    x: 0.5,
                    y: 70.,
                    z: 0.5,
                },
                EntityKind::Player,
                WorldName::new("minecraft:overworld"),
            ),
            MinecraftEntityId(0),
            LocalEntity,
            HasClientLoaded,
        ))
        .id();
    let block_state = partial_world.chunks.set_block_state(
        BlockPos { x: 0, y: 69, z: 0 },
        BlockKind::Stone.into(),
        &world_lock.write().chunks,
    );
    assert!(
        block_state.is_some(),
        "BlockKind state should exist, if this fails that means the chunk wasn't loaded and the block didn't get placed"
    );
    app.update();
    app.world_mut().run_schedule(GameTick);
    app.update();
    {
        let entity_pos = *app.world_mut().get::<Position>(entity).unwrap();
        // delta will change, but it won't move until next tick
        assert_eq!(entity_pos.y, 70.);
        let entity_physics = app.world_mut().get::<Physics>(entity).unwrap();
        assert!(entity_physics.velocity.y < 0.);
    }
    app.world_mut().run_schedule(GameTick);
    app.update();
    {
        let entity_pos = *app.world_mut().get::<Position>(entity).unwrap();
        // the second tick applies the delta to the position, but it also does
        // collision
        assert_eq!(entity_pos.y, 70.);
    }
}

#[test]
fn test_landing_beside_block_does_not_step_up() {
    let mut app = make_test_app();
    let world_lock = insert_overworld(&mut app);
    let mut partial_world = PartialWorld::default();

    partial_world.chunks.set(
        &ChunkPos { x: 0, z: 0 },
        Some(Chunk::default()),
        &mut world_lock.write().chunks,
    );
    let entity = app
        .world_mut()
        .spawn((
            EntityBundle::new(
                Uuid::nil(),
                Vec3 {
                    x: 0.69,
                    y: 70.5,
                    z: 0.5,
                },
                EntityKind::Player,
                WorldName::new("minecraft:overworld"),
            ),
            MinecraftEntityId(0),
            LocalEntity,
            HasClientLoaded,
        ))
        .id();
    for pos in [BlockPos { x: 0, y: 69, z: 0 }, BlockPos { x: 1, y: 70, z: 0 }] {
        let block_state =
            partial_world
                .chunks
                .set_block_state(pos, BlockKind::Stone.into(), &world_lock.write().chunks);
        assert!(block_state.is_some(), "the chunk should be loaded");
    }
    // falling onto the floor at 70 while pushing into the full block beside
    // it: vanilla measures the step from where the fall stopped, so the block
    // (a whole block above the floor) is never climbed even though the
    // pre-landing box was within step height of its top
    app.world_mut().get_mut::<Physics>(entity).unwrap().velocity = Vec3::new(0.05, -0.6, 0.);
    for _ in 0..5 {
        app.world_mut().run_schedule(GameTick);
        app.update();
    }
    let entity_pos = *app.world_mut().get::<Position>(entity).unwrap();
    assert_eq!(entity_pos.y, 70.);
    assert!(entity_pos.x <= 0.7, "x {} went into the block", entity_pos.x);
}

#[test]
fn test_shift_holds_ladder_on_the_tick_it_is_pressed() {
    let mut app = make_test_app();
    let world_lock = insert_overworld(&mut app);
    let mut partial_world = PartialWorld::default();

    partial_world.chunks.set(
        &ChunkPos { x: 0, z: 0 },
        Some(Chunk::default()),
        &mut world_lock.write().chunks,
    );
    let entity = app
        .world_mut()
        .spawn((
            EntityBundle::new(
                Uuid::nil(),
                Vec3 {
                    x: 0.5,
                    y: 70.5,
                    z: 0.5,
                },
                EntityKind::Player,
                WorldName::new("minecraft:overworld"),
            ),
            MinecraftEntityId(0),
            LocalEntity,
            HasClientLoaded,
            GameMode::Survival,
            ClientMovementState {
                trying_to_crouch: true,
                ..Default::default()
            },
        ))
        .id();
    let blocks = [
        (BlockPos { x: 0, y: 69, z: 0 }, BlockKind::Stone),
        (BlockPos { x: 0, y: 70, z: 0 }, BlockKind::Ladder),
        (BlockPos { x: 0, y: 71, z: 0 }, BlockKind::Ladder),
    ];
    for (pos, kind) in blocks {
        let block_state = partial_world
            .chunks
            .set_block_state(pos, kind.into(), &world_lock.write().chunks);
        assert!(block_state.is_some(), "the chunk should be loaded");
    }
    // a first tick finds the ladder at the feet
    app.world_mut().run_schedule(GameTick);
    app.update();
    let held_at = app.world_mut().get::<Position>(entity).unwrap().y;
    // sliding down a ladder with shift held: vanilla's
    // Player.isSuppressingSlidingDownLadder reads the shift key of this tick,
    // so the slide stops at once, before the pose turns to crouching
    app.world_mut().get_mut::<Physics>(entity).unwrap().velocity = Vec3::new(0., -0.3, 0.);
    app.world_mut().run_schedule(GameTick);
    app.update();
    let entity_pos = *app.world_mut().get::<Position>(entity).unwrap();
    assert_eq!(entity_pos.y, held_at);
}

#[test]
fn test_slab_collision() {
    let mut app = make_test_app();
    let world_lock = insert_overworld(&mut app);
    let mut partial_world = PartialWorld::default();

    partial_world.chunks.set(
        &ChunkPos { x: 0, z: 0 },
        Some(Chunk::default()),
        &mut world_lock.write().chunks,
    );
    let entity = app
        .world_mut()
        .spawn((
            EntityBundle::new(
                Uuid::nil(),
                Vec3 {
                    x: 0.5,
                    y: 71.,
                    z: 0.5,
                },
                EntityKind::Player,
                WorldName::new("minecraft:overworld"),
            ),
            MinecraftEntityId(0),
            LocalEntity,
            HasClientLoaded,
        ))
        .id();
    let block_state = partial_world.chunks.set_block_state(
        BlockPos { x: 0, y: 69, z: 0 },
        azalea_block::blocks::StoneSlab {
            kind: azalea_block::properties::SlabKind::Bottom,
            waterlogged: false,
        }
        .into(),
        &world_lock.write().chunks,
    );
    assert!(
        block_state.is_some(),
        "BlockKind state should exist, if this fails that means the chunk wasn't loaded and the block didn't get placed"
    );
    // do a few steps so we fall on the slab
    for _ in 0..20 {
        app.world_mut().run_schedule(GameTick);
        app.update();
    }
    let entity_pos = app.world_mut().get::<Position>(entity).unwrap();
    assert_eq!(entity_pos.y, 69.5);
}

#[test]
fn test_top_slab_collision() {
    let mut app = make_test_app();
    let world_lock = insert_overworld(&mut app);
    let mut partial_world = PartialWorld::default();

    partial_world.chunks.set(
        &ChunkPos { x: 0, z: 0 },
        Some(Chunk::default()),
        &mut world_lock.write().chunks,
    );
    let entity = app
        .world_mut()
        .spawn((
            EntityBundle::new(
                Uuid::nil(),
                Vec3 {
                    x: 0.5,
                    y: 71.,
                    z: 0.5,
                },
                EntityKind::Player,
                WorldName::new("minecraft:overworld"),
            ),
            MinecraftEntityId(0),
            LocalEntity,
            HasClientLoaded,
        ))
        .id();
    let block_state = world_lock.write().chunks.set_block_state(
        BlockPos { x: 0, y: 69, z: 0 },
        azalea_block::blocks::StoneSlab {
            kind: azalea_block::properties::SlabKind::Top,
            waterlogged: false,
        }
        .into(),
    );
    assert!(
        block_state.is_some(),
        "BlockKind state should exist, if this fails that means the chunk wasn't loaded and the block didn't get placed"
    );
    // do a few steps so we fall on the slab
    for _ in 0..20 {
        app.world_mut().run_schedule(GameTick);
        app.update();
    }
    let entity_pos = app.world_mut().get::<Position>(entity).unwrap();
    assert_eq!(entity_pos.y, 70.);
}

#[test]
fn test_weird_wall_collision() {
    let mut app = make_test_app();
    let world_lock = app.world_mut().resource_mut::<Worlds>().get_or_insert(
        WorldName::new("minecraft:overworld"),
        384,
        -64,
        &RegistryHolder::default(),
    );
    let mut partial_world = PartialWorld::default();

    partial_world.chunks.set(
        &ChunkPos { x: 0, z: 0 },
        Some(Chunk::default()),
        &mut world_lock.write().chunks,
    );
    let entity = app
        .world_mut()
        .spawn((
            EntityBundle::new(
                Uuid::nil(),
                Vec3 {
                    x: 0.5,
                    y: 73.,
                    z: 0.5,
                },
                EntityKind::Player,
                WorldName::new("minecraft:overworld"),
            ),
            MinecraftEntityId(0),
            LocalEntity,
            HasClientLoaded,
        ))
        .id();
    let block_state = world_lock.write().chunks.set_block_state(
        BlockPos { x: 0, y: 69, z: 0 },
        azalea_block::blocks::CobblestoneWall {
            east: azalea_block::properties::WallEast::Low,
            north: azalea_block::properties::WallNorth::Low,
            south: azalea_block::properties::WallSouth::Low,
            west: azalea_block::properties::WallWest::Low,
            up: false,
            waterlogged: false,
        }
        .into(),
    );
    assert!(
        block_state.is_some(),
        "BlockKind state should exist, if this fails that means the chunk wasn't loaded and the block didn't get placed"
    );
    // do a few steps so we fall on the wall
    for _ in 0..20 {
        app.world_mut().run_schedule(GameTick);
        app.update();
    }

    let entity_pos = app.world_mut().get::<Position>(entity).unwrap();
    assert_eq!(entity_pos.y, 70.5);
}

#[test]
fn test_negative_coordinates_weird_wall_collision() {
    let mut app = make_test_app();
    let world_lock = app.world_mut().resource_mut::<Worlds>().get_or_insert(
        WorldName::new("minecraft:overworld"),
        384,
        -64,
        &RegistryHolder::default(),
    );
    let mut partial_world = PartialWorld::default();

    partial_world.chunks.set(
        &ChunkPos { x: -1, z: -1 },
        Some(Chunk::default()),
        &mut world_lock.write().chunks,
    );
    let entity = app
        .world_mut()
        .spawn((
            EntityBundle::new(
                Uuid::nil(),
                Vec3 {
                    x: -7.5,
                    y: 73.,
                    z: -7.5,
                },
                EntityKind::Player,
                WorldName::new("minecraft:overworld"),
            ),
            MinecraftEntityId(0),
            LocalEntity,
            HasClientLoaded,
        ))
        .id();
    let block_state = world_lock.write().chunks.set_block_state(
        BlockPos {
            x: -8,
            y: 69,
            z: -8,
        },
        azalea_block::blocks::CobblestoneWall {
            east: azalea_block::properties::WallEast::Low,
            north: azalea_block::properties::WallNorth::Low,
            south: azalea_block::properties::WallSouth::Low,
            west: azalea_block::properties::WallWest::Low,
            up: false,
            waterlogged: false,
        }
        .into(),
    );
    assert!(
        block_state.is_some(),
        "BlockKind state should exist, if this fails that means the chunk wasn't loaded and the block didn't get placed"
    );
    // do a few steps so we fall on the wall
    for _ in 0..20 {
        app.world_mut().run_schedule(GameTick);
        app.update();
    }

    let entity_pos = app.world_mut().get::<Position>(entity).unwrap();
    assert_eq!(entity_pos.y, 70.5);
}

#[test]
fn spawn_and_unload_world() {
    let mut app = make_test_app();
    let world_lock = app.world_mut().resource_mut::<Worlds>().get_or_insert(
        WorldName::new("minecraft:overworld"),
        384,
        -64,
        &RegistryHolder::default(),
    );
    let mut partial_world = PartialWorld::default();

    partial_world.chunks.set(
        &ChunkPos { x: -1, z: -1 },
        Some(Chunk::default()),
        &mut world_lock.write().chunks,
    );
    let _entity = app
        .world_mut()
        .spawn((
            EntityBundle::new(
                Uuid::nil(),
                Vec3 {
                    x: -7.5,
                    y: 73.,
                    z: -7.5,
                },
                EntityKind::Player,
                WorldName::new("minecraft:overworld"),
            ),
            MinecraftEntityId(0),
            LocalEntity,
            HasClientLoaded,
        ))
        .id();

    // do a tick
    app.world_mut().run_schedule(GameTick);
    app.update();

    // now unload the partial_world and world_lock
    drop(partial_world);
    drop(world_lock);

    // do another tick
    app.world_mut().run_schedule(GameTick);
    app.update();
}

#[test]
fn test_afk_pool() {
    let mut app = make_test_app();
    let world_lock = insert_overworld(&mut app);
    let mut partial_world = PartialWorld::default();

    partial_world.chunks.set(
        &ChunkPos { x: 0, z: 0 },
        Some(Chunk::default()),
        &mut world_lock.write().chunks,
    );
    let setblock = |x: i32, y: i32, z: i32, b: BlockState| {
        world_lock
            .write()
            .chunks
            .set_block_state(BlockPos { x, y, z }, b);
    };

    let stone = azalea_block::blocks::Stone.into();
    let sign = azalea_block::blocks::OakSign {
        rotation: azalea_block::properties::Rotation::_0,
        waterlogged: false,
    }
    .into();
    let water = |level: u8| {
        BlockState::from(azalea_block::blocks::Water {
            level: WaterLevel::from(to_or_from_legacy_fluid_level(level) as BlockStateIntegerRepr),
        })
    };

    let mut y = 69;

    // first layer
    {
        setblock(1, y, 1, stone);
        setblock(2, y, 1, stone);
        setblock(3, y, 1, stone);
        setblock(3, y, 2, stone);
        setblock(3, y, 3, stone);
        setblock(2, y, 3, stone);
        setblock(1, y, 3, stone);
        setblock(1, y, 2, stone);
    }
    // second layer
    y += 1;
    {
        setblock(1, y, 0, stone);
        setblock(2, y, 0, stone);
        setblock(3, y, 0, stone);

        setblock(0, y, 1, stone);
        setblock(0, y, 2, stone);
        setblock(0, y, 3, stone);

        setblock(1, y, 4, stone);
        setblock(2, y, 4, stone);
        setblock(3, y, 4, stone);

        setblock(4, y, 1, stone);
        setblock(4, y, 2, stone);
        setblock(4, y, 3, stone);

        // middle block
        setblock(2, y, 2, stone);

        // sign
        setblock(1, y, 1, sign);

        // water
        setblock(1, y, 2, water(8));
        setblock(1, y, 3, water(7));
        setblock(2, y, 3, water(6));
        setblock(3, y, 3, water(5));
        setblock(3, y, 2, water(4));
        setblock(3, y, 1, water(3));
        setblock(2, y, 1, water(2));
    }
    // third layer
    y += 1;
    {
        setblock(1, y, 1, water(8));
        setblock(2, y, 1, sign);
    }

    let entity = app
        .world_mut()
        .spawn((
            EntityBundle::new(
                Uuid::nil(),
                Vec3 {
                    x: 3.5,
                    y: 70.,
                    z: 1.5,
                },
                EntityKind::Player,
                WorldName::new("minecraft:overworld"),
            ),
            MinecraftEntityId(0),
            LocalEntity,
            HasClientLoaded,
        ))
        .id();

    let mut blocks_visited = Vec::new();
    let mut loops_done = 0;

    for _ in 0..300 {
        app.world_mut().run_schedule(GameTick);
        app.update();

        let entity_pos = app.world_mut().get::<Position>(entity).unwrap();
        let entity_block_pos = BlockPos::from(entity_pos);

        if !blocks_visited.contains(&entity_block_pos) {
            blocks_visited.push(entity_block_pos);

            if blocks_visited.len() == 8 {
                loops_done += 1;
                blocks_visited.clear();
            }
        }
    }

    assert_eq!(
        blocks_visited.into_iter().collect::<Vec<_>>(),
        vec![
            BlockPos::new(3, 70, 2),
            BlockPos::new(3, 70, 1),
            BlockPos::new(2, 70, 1),
            BlockPos::new(1, 70, 1),
        ]
    );
    assert_eq!(loops_done, 1);
}

/// The vertical speed of a player after one tick in water where every block is
/// a bubble column that drags down.
fn vertical_speed_after_a_tick_in_bubble_columns(x: f64, z: f64) -> f64 {
    let mut app = make_test_app();
    let world_lock = insert_overworld(&mut app);
    let mut partial_world = PartialWorld::default();

    partial_world.chunks.set(
        &ChunkPos { x: 0, z: 0 },
        Some(Chunk::default()),
        &mut world_lock.write().chunks,
    );
    let column = BlockState::from(azalea_block::blocks::BubbleColumn { drag: true });
    for x in 0..4 {
        for y in 66..76 {
            for z in 0..4 {
                world_lock
                    .write()
                    .chunks
                    .set_block_state(BlockPos { x, y, z }, column);
            }
        }
    }

    let entity = app
        .world_mut()
        .spawn((
            EntityBundle::new(
                Uuid::nil(),
                Vec3 { x, y: 70.1, z },
                EntityKind::Player,
                WorldName::new("minecraft:overworld"),
            ),
            MinecraftEntityId(0),
            LocalEntity,
            HasClientLoaded,
        ))
        .id();
    app.world_mut().run_schedule(GameTick);
    app.update();

    app.world_mut().get::<Physics>(entity).unwrap().velocity.y
}

#[test]
fn test_every_bubble_column_touched_pushes() {
    // two blocks high in one column, then the same two in two columns side by
    // side
    let in_one = vertical_speed_after_a_tick_in_bubble_columns(1.5, 1.5);
    let in_two = vertical_speed_after_a_tick_in_bubble_columns(2.0, 1.5);

    assert!(
        (in_two - in_one + 0.06).abs() < 1.0e-6,
        "in one column {in_one}, in two {in_two}"
    );
}

/// The vertical speed after one tick of a player that rises past the edge of
/// the block at `column`, which holds a bubble column that drags down, and
/// moves away from it sideways in the same tick.
fn vertical_speed_after_passing(column: BlockPos) -> f64 {
    let mut app = make_test_app();
    let world_lock = insert_overworld(&mut app);
    let mut partial_world = PartialWorld::default();

    partial_world.chunks.set(
        &ChunkPos { x: 0, z: 0 },
        Some(Chunk::default()),
        &mut world_lock.write().chunks,
    );
    world_lock.write().chunks.set_block_state(
        column,
        BlockState::from(azalea_block::blocks::BubbleColumn { drag: true }),
    );

    let entity = app
        .world_mut()
        .spawn((
            EntityBundle::new(
                Uuid::nil(),
                Vec3 {
                    x: 1.29,
                    y: 70.15,
                    z: 1.5,
                },
                EntityKind::Player,
                WorldName::new("minecraft:overworld"),
            ),
            MinecraftEntityId(0),
            LocalEntity,
            HasClientLoaded,
        ))
        .id();
    app.world_mut().get_mut::<Physics>(entity).unwrap().velocity = Vec3::new(0.1, 0.1, 0.);
    app.world_mut().run_schedule(GameTick);
    app.update();

    app.world_mut().get::<Physics>(entity).unwrap().velocity.y
}

#[test]
fn test_bubble_column_touched_on_the_way_pushes() {
    // the head reaches y 72 before the body leaves x 0, so the block there is
    // touched on the way though neither at the start nor at the end
    let beside = vertical_speed_after_passing(BlockPos::new(0, 72, 1));
    let away = vertical_speed_after_passing(BlockPos::new(8, 72, 8));

    assert!(
        (beside - away + 0.03).abs() < 1.0e-6,
        "beside {beside}, away {away}"
    );
}

/// The vertical speed after one tick of a player that sinks with its head over
/// the surface of a bubble column that drags down.
fn vertical_speed_sinking_at_the_surface() -> f64 {
    let mut app = make_test_app();
    let world_lock = insert_overworld(&mut app);
    let mut partial_world = PartialWorld::default();

    partial_world.chunks.set(
        &ChunkPos { x: 0, z: 0 },
        Some(Chunk::default()),
        &mut world_lock.write().chunks,
    );
    let column = BlockState::from(azalea_block::blocks::BubbleColumn { drag: true });
    for y in 66..76 {
        world_lock
            .write()
            .chunks
            .set_block_state(BlockPos { x: 1, y, z: 1 }, column);
    }

    let entity = app
        .world_mut()
        .spawn((
            EntityBundle::new(
                Uuid::nil(),
                Vec3 {
                    x: 1.5,
                    y: 74.5,
                    z: 1.5,
                },
                EntityKind::Player,
                WorldName::new("minecraft:overworld"),
            ),
            MinecraftEntityId(0),
            LocalEntity,
            HasClientLoaded,
        ))
        .id();
    app.world_mut().get_mut::<Physics>(entity).unwrap().velocity = Vec3::new(0., -0.34, 0.);
    app.world_mut().run_schedule(GameTick);
    app.update();

    app.world_mut().get::<Physics>(entity).unwrap().velocity.y
}

#[test]
fn test_sinking_body_touches_the_surface_of_a_bubble_column_first() {
    // the block at the surface drags a body to -0.9 at most and those under it
    // to -0.3, so the speed tells which came last; the order must hold every
    // time
    for _ in 0..20 {
        let speed = vertical_speed_sinking_at_the_surface();
        assert!((speed + 0.3).abs() < 1.0e-6, "sank at {speed}");
    }
}

#[test]
fn test_blocks_between_corners_follow_the_move() {
    let blocks = BlockPos::between_corners_in_direction(
        BlockPos::new(0, 0, 0),
        BlockPos::new(1, 1, 1),
        Vec3::new(0.1, -0.5, -0.2),
    );
    let expected = [
        (0, 1, 1),
        (1, 1, 1),
        (0, 1, 0),
        (1, 1, 0),
        (0, 0, 1),
        (1, 0, 1),
        (0, 0, 0),
        (1, 0, 0),
    ]
    .map(|(x, y, z)| BlockPos::new(x, y, z));
    assert_eq!(blocks, expected);
}
