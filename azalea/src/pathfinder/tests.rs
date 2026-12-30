use std::{
    collections::HashSet,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use azalea_block::BlockState;
use azalea_client::movement::ServerTeleported;
use azalea_core::position::{BlockPos, ChunkPos, Vec3};
use azalea_entity::{Physics, Position};
use azalea_registry::builtin::BlockKind;
use azalea_world::{Chunk, ChunkStorage, PartialChunkStorage};

use super::{
    ExecutingPath, GotoEvent, Pathfinder,
    astar::PathfinderTimeout,
    goals::BlockPosGoal,
    moves,
    simulation::{SimulatedPlayerBundle, Simulation},
};
use crate::pathfinder::goto_event::PathfinderOpts;

fn setup_blockposgoal_simulation(
    partial_chunks: &mut PartialChunkStorage,
    start_pos: BlockPos,
    end_pos: BlockPos,
    solid_blocks: &[BlockPos],
) -> Simulation {
    let mut simulation = setup_simulation_world(partial_chunks, start_pos, solid_blocks, &[]);

    // you can uncomment this while debugging tests to get trace logs
    // simulation.app.add_plugins(bevy_log::LogPlugin {
    //     level: bevy_log::Level::TRACE,
    //     filter: "".to_owned(),
    //     ..Default::default()
    // });

    simulation.app.world_mut().write_message(GotoEvent {
        entity: simulation.entity,
        goal: Arc::new(BlockPosGoal(end_pos)),
        opts: PathfinderOpts {
            successors_fn: moves::default_move,
            allow_mining: false,
            retry_on_no_path: true,
            min_timeout: PathfinderTimeout::Nodes(1_000_000),
            max_timeout: PathfinderTimeout::Nodes(5_000_000),
            extension_timeout: None,
        },
    });
    simulation
}

fn setup_simulation_world(
    partial_chunks: &mut PartialChunkStorage,
    start_pos: BlockPos,
    solid_blocks: &[BlockPos],
    extra_blocks: &[(BlockPos, BlockState)],
) -> Simulation {
    let mut chunk_positions = HashSet::new();
    for block_pos in solid_blocks {
        chunk_positions.insert(ChunkPos::from(block_pos));
    }
    for (block_pos, _) in extra_blocks {
        chunk_positions.insert(ChunkPos::from(block_pos));
    }

    let mut chunks = ChunkStorage::default();
    for chunk_pos in chunk_positions {
        partial_chunks.set(&chunk_pos, Some(Chunk::default()), &mut chunks);
    }
    for block_pos in solid_blocks {
        chunks.set_block_state(*block_pos, BlockKind::Stone.into());
    }
    for (block_pos, block_state) in extra_blocks {
        chunks.set_block_state(*block_pos, *block_state);
    }

    let player = SimulatedPlayerBundle::new(start_pos.center_bottom());
    Simulation::new(chunks, player)
}

pub fn assert_simulation_reaches(simulation: &mut Simulation, ticks: usize, end_pos: BlockPos) {
    wait_until_bot_starts_moving(simulation);
    for _ in 0..ticks {
        simulation.tick();
    }
    assert_eq!(BlockPos::from(simulation.position()), end_pos);
}

pub fn wait_until_bot_starts_moving(simulation: &mut Simulation) {
    let start_pos = simulation.position();
    let start_time = Instant::now();
    while simulation.position() == start_pos
        && !simulation.is_mining()
        && start_time.elapsed() < Duration::from_millis(5000)
    {
        simulation.tick();
        thread::yield_now();
    }
}

#[test]
fn test_simple_forward() {
    let mut partial_chunks = PartialChunkStorage::default();
    let mut simulation = setup_blockposgoal_simulation(
        &mut partial_chunks,
        BlockPos::new(0, 71, 0),
        BlockPos::new(0, 71, 1),
        &[BlockPos::new(0, 70, 0), BlockPos::new(0, 70, 1)],
    );
    assert_simulation_reaches(&mut simulation, 20, BlockPos::new(0, 71, 1));
}

#[test]
fn test_double_diagonal_with_walls() {
    let mut partial_chunks = PartialChunkStorage::default();
    let mut simulation = setup_blockposgoal_simulation(
        &mut partial_chunks,
        BlockPos::new(0, 71, 0),
        BlockPos::new(2, 71, 2),
        &[
            BlockPos::new(0, 70, 0),
            BlockPos::new(1, 70, 1),
            BlockPos::new(2, 70, 2),
            BlockPos::new(1, 72, 0),
            BlockPos::new(2, 72, 1),
        ],
    );
    assert_simulation_reaches(&mut simulation, 30, BlockPos::new(2, 71, 2));
}

#[test]
fn test_jump_with_sideways_momentum() {
    let mut partial_chunks = PartialChunkStorage::default();
    let mut simulation = setup_blockposgoal_simulation(
        &mut partial_chunks,
        BlockPos::new(0, 71, 3),
        BlockPos::new(5, 76, 0),
        &[
            BlockPos::new(0, 70, 3),
            BlockPos::new(0, 70, 2),
            BlockPos::new(0, 70, 1),
            BlockPos::new(0, 70, 0),
            BlockPos::new(1, 71, 0),
            BlockPos::new(2, 72, 0),
            BlockPos::new(3, 73, 0),
            BlockPos::new(4, 74, 0),
            BlockPos::new(5, 75, 0),
        ],
    );
    assert_simulation_reaches(&mut simulation, 120, BlockPos::new(5, 76, 0));
}

#[test]
fn test_parkour_2_block_gap() {
    let mut partial_chunks = PartialChunkStorage::default();
    let mut simulation = setup_blockposgoal_simulation(
        &mut partial_chunks,
        BlockPos::new(0, 71, 0),
        BlockPos::new(0, 71, 3),
        &[BlockPos::new(0, 70, 0), BlockPos::new(0, 70, 3)],
    );
    assert_simulation_reaches(&mut simulation, 40, BlockPos::new(0, 71, 3));
}

#[test]
fn test_descend_and_parkour_2_block_gap() {
    let mut partial_chunks = PartialChunkStorage::default();
    let mut simulation = setup_blockposgoal_simulation(
        &mut partial_chunks,
        BlockPos::new(0, 71, 0),
        BlockPos::new(3, 67, 4),
        &[
            BlockPos::new(0, 70, 0),
            BlockPos::new(0, 69, 1),
            BlockPos::new(0, 68, 2),
            BlockPos::new(0, 67, 3),
            BlockPos::new(0, 66, 4),
            BlockPos::new(3, 66, 4),
        ],
    );
    assert_simulation_reaches(&mut simulation, 100, BlockPos::new(3, 67, 4));
}

#[test]
fn test_small_descend_and_parkour_2_block_gap() {
    let mut partial_chunks = PartialChunkStorage::default();
    let mut simulation = setup_blockposgoal_simulation(
        &mut partial_chunks,
        BlockPos::new(0, 71, 0),
        BlockPos::new(0, 70, 5),
        &[
            BlockPos::new(0, 70, 0),
            BlockPos::new(0, 70, 1),
            BlockPos::new(0, 69, 2),
            BlockPos::new(0, 69, 5),
        ],
    );
    assert_simulation_reaches(&mut simulation, 40, BlockPos::new(0, 70, 5));
}

#[test]
fn test_quickly_descend() {
    let mut partial_chunks = PartialChunkStorage::default();
    let mut simulation = setup_blockposgoal_simulation(
        &mut partial_chunks,
        BlockPos::new(0, 71, 0),
        BlockPos::new(0, 68, 3),
        &[
            BlockPos::new(0, 70, 0),
            BlockPos::new(0, 69, 1),
            BlockPos::new(0, 68, 2),
            BlockPos::new(0, 67, 3),
        ],
    );
    assert_simulation_reaches(&mut simulation, 60, BlockPos::new(0, 68, 3));
}

#[test]
fn test_2_gap_ascend_thrice() {
    let mut partial_chunks = PartialChunkStorage::default();
    let mut simulation = setup_blockposgoal_simulation(
        &mut partial_chunks,
        BlockPos::new(0, 71, 0),
        BlockPos::new(3, 74, 0),
        &[
            BlockPos::new(0, 70, 0),
            BlockPos::new(0, 71, 3),
            BlockPos::new(3, 72, 3),
            BlockPos::new(3, 73, 0),
        ],
    );
    assert_simulation_reaches(&mut simulation, 60, BlockPos::new(3, 74, 0));
}

#[test]
fn test_consecutive_3_gap_parkour() {
    let mut partial_chunks = PartialChunkStorage::default();
    let mut simulation = setup_blockposgoal_simulation(
        &mut partial_chunks,
        BlockPos::new(0, 71, 0),
        BlockPos::new(4, 71, 12),
        &[
            BlockPos::new(0, 70, 0),
            BlockPos::new(0, 70, 4),
            BlockPos::new(0, 70, 8),
            BlockPos::new(0, 70, 12),
            BlockPos::new(4, 70, 12),
        ],
    );
    assert_simulation_reaches(&mut simulation, 80, BlockPos::new(4, 71, 12));
}

#[test]
fn test_jumps_with_more_sideways_momentum() {
    let mut partial_chunks = PartialChunkStorage::default();
    let mut simulation = setup_blockposgoal_simulation(
        &mut partial_chunks,
        BlockPos::new(0, 71, 0),
        BlockPos::new(4, 74, 9),
        &[
            BlockPos::new(0, 70, 0),
            BlockPos::new(0, 70, 1),
            BlockPos::new(0, 70, 2),
            BlockPos::new(0, 71, 3),
            BlockPos::new(0, 72, 6),
            BlockPos::new(0, 73, 9),
            // this is the point where the bot might fall if it has too much momentum
            BlockPos::new(2, 73, 9),
            BlockPos::new(4, 73, 9),
        ],
    );
    assert_simulation_reaches(&mut simulation, 80, BlockPos::new(4, 74, 9));
}

#[test]
fn test_mine_through_non_colliding_block() {
    let mut partial_chunks = PartialChunkStorage::default();

    let mut simulation = setup_simulation_world(
        &mut partial_chunks,
        BlockPos::new(0, 72, 1),
        &[BlockPos::new(0, 71, 1)],
        &[
            (BlockPos::new(0, 71, 0), BlockKind::SculkVein.into()),
            (BlockPos::new(0, 70, 0), BlockKind::GrassBlock.into()),
            // this is an extra check to make sure that we don't accidentally break the block
            // below (since tnt will break instantly)
            (BlockPos::new(0, 69, 0), BlockKind::Tnt.into()),
        ],
    );

    simulation.app.world_mut().write_message(GotoEvent {
        entity: simulation.entity,
        goal: Arc::new(BlockPosGoal(BlockPos::new(0, 70, 0))),
        opts: PathfinderOpts::new()
            .min_timeout(PathfinderTimeout::Nodes(1_000_000))
            .max_timeout(PathfinderTimeout::Nodes(5_000_000)),
    });

    assert_simulation_reaches(&mut simulation, 200, BlockPos::new(0, 70, 0));
}

/// A flat strip along z with a path from its start to its end under way.
fn setup_flat_walk(partial_chunks: &mut PartialChunkStorage, length: i32) -> Simulation {
    let floor = (0..=length)
        .map(|z| BlockPos::new(0, 70, z))
        .collect::<Vec<_>>();
    let mut simulation = setup_blockposgoal_simulation(
        partial_chunks,
        BlockPos::new(0, 71, 0),
        BlockPos::new(0, 71, length),
        &floor,
    );
    wait_until_bot_starts_moving(&mut simulation);
    simulation
}

#[test]
fn test_patched_path_repeats_no_node() {
    let mut partial_chunks = PartialChunkStorage::default();
    let mut simulation = setup_flat_walk(&mut partial_chunks, 45);

    let entity = simulation.entity;
    simulation
        .app
        .world_mut()
        .entity_mut(entity)
        .insert(ServerTeleported);
    simulation.tick();
    assert!(
        simulation
            .app
            .world()
            .get::<ServerTeleported>(entity)
            .is_none(),
        "the path was not patched"
    );

    let executing_path = simulation
        .app
        .world()
        .get::<ExecutingPath>(entity)
        .expect("the walk should still be under way");
    let nodes = executing_path
        .path
        .iter()
        .map(|edge| edge.movement.target)
        .collect::<Vec<_>>();
    assert!(nodes.len() > 25, "the rest of the path was lost: {nodes:?}");
    assert!(
        nodes.windows(2).all(|pair| pair[0] != pair[1]),
        "a node was repeated: {nodes:?}"
    );
    assert!(!executing_path.is_path_partial);

    for _ in 0..240 {
        simulation.tick();
    }
    assert_eq!(
        BlockPos::from(simulation.position()),
        BlockPos::new(0, 71, 45)
    );
}

#[test]
fn test_teleport_before_goto_is_not_patched() {
    let mut partial_chunks = PartialChunkStorage::default();
    let mut simulation = setup_blockposgoal_simulation(
        &mut partial_chunks,
        BlockPos::new(0, 71, 0),
        BlockPos::new(0, 71, 3),
        &(0..=3).map(|z| BlockPos::new(0, 70, z)).collect::<Vec<_>>(),
    );
    let entity = simulation.entity;
    simulation
        .app
        .world_mut()
        .entity_mut(entity)
        .insert(ServerTeleported);
    // the walk has no path to patch yet
    simulation.tick();
    assert!(
        simulation
            .app
            .world()
            .get::<ServerTeleported>(entity)
            .is_none()
    );
    assert_simulation_reaches(&mut simulation, 40, BlockPos::new(0, 71, 3));
}

#[test]
fn test_partial_path_is_extended_in_time() {
    let mut partial_chunks = PartialChunkStorage::default();
    let floor = (0..=40)
        .map(|z| BlockPos::new(0, 70, z))
        .collect::<Vec<_>>();
    let mut simulation = setup_blockposgoal_simulation(
        &mut partial_chunks,
        BlockPos::new(0, 71, 0),
        BlockPos::new(0, 71, 200),
        &floor,
    );
    wait_until_bot_starts_moving(&mut simulation);

    let mut extensions = vec![];
    for _ in 0..300 {
        simulation.tick();
        let Some(path) = simulation
            .app
            .world()
            .get::<ExecutingPath>(simulation.entity)
        else {
            break;
        };
        if path.extended_from.is_some() && extensions.last() != Some(&path.extended_from) {
            extensions.push(path.extended_from);
        }
        assert!(
            path.path.len() > 20 || path.path.is_empty() || path.extended_from.is_some(),
            "{} nodes left and nothing searched for",
            path.path.len()
        );
    }
    let end = BlockPos::new(0, 71, 40);
    // the second search is left out if the first one is still running by then
    assert_eq!(extensions.first(), Some(&Some((end, false))));
    assert!(extensions.len() <= 2, "searched too often: {extensions:?}");
}

#[test]
fn test_teleport_into_the_air_is_patched_after_landing() {
    let mut partial_chunks = PartialChunkStorage::default();
    let mut simulation = setup_flat_walk(&mut partial_chunks, 45);
    let entity = simulation.entity;

    let above = BlockPos::new(0, 76, 2).center_bottom();
    let mut player = simulation.app.world_mut().entity_mut(entity);
    **player.get_mut::<Position>().unwrap() = above;
    let mut physics = player.get_mut::<Physics>().unwrap();
    physics.set_on_ground(false);
    physics.velocity = Vec3::ZERO;
    player.insert(ServerTeleported);

    let mut ticks_in_air = 0;
    for _ in 0..40 {
        simulation.tick();
        if simulation.physics().on_ground() {
            break;
        }
        ticks_in_air += 1;
        let world = simulation.app.world();
        assert!(world.get::<ServerTeleported>(entity).is_some());
        assert!(!world.get::<ExecutingPath>(entity).unwrap().path.is_empty());
    }
    assert!(ticks_in_air > 5, "only {ticks_in_air} ticks in the air");
    let landed = simulation.position();
    assert!(
        (landed.z - above.z).abs() < 0.5,
        "walked on in the air to {landed:?}"
    );

    simulation.tick();
    simulation.tick();
    assert!(
        simulation
            .app
            .world()
            .get::<ServerTeleported>(entity)
            .is_none()
    );
    for _ in 0..240 {
        simulation.tick();
    }
    assert_eq!(
        BlockPos::from(simulation.position()),
        BlockPos::new(0, 71, 45)
    );
}

#[test]
fn test_patch_that_drops_an_extension_leaves_the_path_partial() {
    let mut partial_chunks = PartialChunkStorage::default();
    let mut simulation = setup_flat_walk(&mut partial_chunks, 45);
    let entity = simulation.entity;

    // an extension that reaches the goal was found while the server moved us
    let mut player = simulation.app.world_mut().entity_mut(entity);
    let mut executing_path = player.get_mut::<ExecutingPath>().unwrap();
    let whole = executing_path.path.clone();
    executing_path.path.truncate(20);
    executing_path.queued_path = Some(whole);
    executing_path.is_path_partial = false;
    player.insert(ServerTeleported);
    simulation.tick();

    let world = simulation.app.world();
    assert!(world.get::<ServerTeleported>(entity).is_none());
    let executing_path = world.get::<ExecutingPath>(entity).unwrap();
    assert!(executing_path.is_path_partial);
    assert_simulation_reaches(&mut simulation, 240, BlockPos::new(0, 71, 45));
}

#[test]
fn test_extended_path_is_joined_without_a_stop() {
    let mut partial_chunks = PartialChunkStorage::default();
    // too wide to jump over, and filled once the first path was found
    let gap = 60..=66;
    let floor = (0..=120)
        .filter(|z| !gap.contains(z))
        .map(|z| BlockPos::new(0, 70, z))
        .collect::<Vec<_>>();
    let mut simulation =
        setup_simulation_world(&mut partial_chunks, BlockPos::new(0, 71, 0), &floor, &[]);
    let entity = simulation.entity;
    simulation.app.world_mut().write_message(GotoEvent {
        entity,
        goal: Arc::new(BlockPosGoal(BlockPos::new(0, 71, 120))),
        opts: PathfinderOpts {
            successors_fn: moves::default_move,
            allow_mining: false,
            retry_on_no_path: true,
            min_timeout: PathfinderTimeout::Nodes(50),
            max_timeout: PathfinderTimeout::Nodes(5_000_000),
            extension_timeout: None,
        },
    });
    wait_until_bot_starts_moving(&mut simulation);
    let first = &simulation.app.world().get::<ExecutingPath>(entity).unwrap();
    assert!(first.is_path_partial, "the first path was not partial");
    for z in gap {
        simulation
            .world
            .write()
            .chunks
            .set_block_state(BlockPos::new(0, 70, z), BlockKind::Stone.into());
    }

    let goal = BlockPos::new(0, 71, 120);
    let mut last = simulation.position();
    for _ in 0..900 {
        simulation.tick();
        thread::sleep(Duration::from_millis(1));
        let now = simulation.position();
        if BlockPos::from(now) == goal {
            break;
        }
        assert!(now.z > last.z, "stood still or went back at {now:?}");
        last = now;
        if let Some(opts) = &simulation
            .app
            .world()
            .get::<Pathfinder>(entity)
            .unwrap()
            .opts
        {
            assert!(
                matches!(opts.min_timeout, PathfinderTimeout::Nodes(50)),
                "an extension's timeout was kept"
            );
        }
    }
    assert_eq!(BlockPos::from(simulation.position()), goal);
}
