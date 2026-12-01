// How entity updates are processed (to avoid issues with shared worlds)
// - each bot contains a map of { entity id: updates received }
// - the shared world also contains a canonical "true" updates received for each
//   entity
// - when a client loads an entity, its "updates received" is set to the same as
//   the global "updates received"
// - when the shared world sees an entity for the first time, the "updates
//   received" is set to 1.
// - clients can force the shared "updates received" to 0 to make it so certain
//   entities (i.e. other bots in our swarm) don't get confused and updated by
//   other bots
// - when a client gets an update to an entity, we check if our "updates
//   received" is the same as the shared world's "updates received": if it is,
//   then process the update and increment the client's and shared world's
//   "updates received" if not, then we simply increment our local "updates
//   received" and do nothing else

use std::sync::Arc;

use azalea_core::entity_id::MinecraftEntityId;
use azalea_entity::LocalEntity;
use azalea_world::PartialWorld;
use bevy_ecs::prelude::*;
use derive_more::{Deref, DerefMut};
use parking_lot::RwLock;
use tracing::{debug, warn};

use crate::packet::as_system;

/// An [`EntityCommand`] that applies a "relative update" to an entity, which
/// means this update won't be run multiple times by different clients in the
/// same world.
///
/// This is used to avoid a bug where when there's multiple clients in the same
/// world and an entity sends a relative move packet to all clients, its
/// position gets desynced since the relative move is applied multiple times.
///
/// Don't use this unless you actually got an entity update packet that all
/// other clients within render distance will get too. You usually don't need
/// this when the change isn't relative either.
pub struct RelativeEntityUpdate {
    pub partial_world: Arc<RwLock<PartialWorld>>,
    // a function that takes the entity and updates it
    pub update: Box<dyn FnOnce(&mut EntityWorldMut) + Send + Sync>,
    /// Whether the update sets the entity's state outright, so applying it
    /// again changes nothing: it always applies and brings this client's
    /// count back to the shared one ([`resync_entity_update`]).
    pub absolute: bool,
}
impl RelativeEntityUpdate {
    pub fn new(
        partial_world: Arc<RwLock<PartialWorld>>,
        update: impl FnOnce(&mut EntityWorldMut) + Send + Sync + 'static,
    ) -> Self {
        Self {
            partial_world,
            update: Box::new(update),
            absolute: false,
        }
    }

    /// The same update for one that sets the entity's state outright.
    #[must_use]
    pub fn absolute(mut self) -> Self {
        self.absolute = true;
        self
    }
}

/// A component that counts the number of times this entity has been modified.
///
/// This is used for making sure two clients don't do the same relative update
/// on an entity.
///
/// If an entity is local (i.e. it's a client/LocalEntity), this component
/// should NOT be present in the entity.
#[derive(Component, Debug, Deref, DerefMut)]
pub struct UpdatesReceived(u32);

pub type EntityUpdateQuery<'world, 'state, 'a> = Query<
    'world,
    'state,
    (
        &'a MinecraftEntityId,
        Option<&'a UpdatesReceived>,
        Option<&'a LocalEntity>,
    ),
>;

/// See [`RelativeEntityUpdate`] for details.
///
/// Calling this function will have the same effect as using the Command, but
/// it's more performant than the Command.
pub fn should_apply_entity_update(
    commands: &mut Commands,
    partial_world: &mut PartialWorld,
    entity: Entity,
    entity_update_query: EntityUpdateQuery,
) -> bool {
    let partial_entity_infos = &mut partial_world.entity_infos;

    if Some(entity) == partial_entity_infos.owner_entity {
        // if the entity owns this partial world, it's always allowed to update
        // itself
        return true;
    };

    let Ok((minecraft_entity_id, updates_received, local_entity)) = entity_update_query.get(entity)
    else {
        // this can happen when the entity despawns in the same Update that we
        // got a relative update for it
        debug!("called should_apply_entity_update on an entity with missing components {entity:?}");
        return false;
    };

    if local_entity.is_some() {
        // a client tried to update another client, which isn't allowed
        return false;
    }

    let this_client_updates_received = partial_entity_infos
        .updates_received
        .get(minecraft_entity_id)
        .copied();

    let can_update = if let Some(updates_received) = updates_received {
        this_client_updates_received.unwrap_or(1) == **updates_received
    } else {
        // no UpdatesReceived means the entity was just spawned
        true
    };
    if can_update {
        let new_updates_received = this_client_updates_received.unwrap_or(0) + 1;
        partial_entity_infos
            .updates_received
            .insert(*minecraft_entity_id, new_updates_received);

        commands
            .entity(entity)
            .insert(UpdatesReceived(new_updates_received));

        return true;
    }
    // count the update all the same, so this client stays in step with the
    // shared count and can take over applying when the client that applies
    // stops getting the entity's updates
    partial_entity_infos
        .updates_received
        .insert(*minecraft_entity_id, this_client_updates_received.unwrap_or(0) + 1);
    false
}

/// Whether an update that sets an entity's state outright (an absolute
/// position) may be applied by this client: always, but for a local entity,
/// as applying it again changes nothing. It sets this client's count to the
/// shared one, so a client that missed updates (the entity out of its view for
/// a while) can apply relative updates again; without it, an entity whose
/// updates only such clients still got stood still in the shared world while
/// it moved on the server.
pub fn resync_entity_update(
    commands: &mut Commands,
    partial_world: &mut PartialWorld,
    entity: Entity,
    entity_update_query: EntityUpdateQuery,
) -> bool {
    let partial_entity_infos = &mut partial_world.entity_infos;
    if Some(entity) == partial_entity_infos.owner_entity {
        return true;
    }
    let Ok((minecraft_entity_id, updates_received, local_entity)) = entity_update_query.get(entity)
    else {
        debug!("called resync_entity_update on an entity with missing components {entity:?}");
        return false;
    };
    if local_entity.is_some() {
        return false;
    }
    let shared = match updates_received {
        Some(updates_received) => **updates_received,
        None => {
            commands.entity(entity).insert(UpdatesReceived(1));
            1
        }
    };
    partial_entity_infos
        .updates_received
        .insert(*minecraft_entity_id, shared);
    true
}

impl EntityCommand for RelativeEntityUpdate {
    type Out = ();

    fn apply(self, mut entity_mut: EntityWorldMut) {
        let partial_world = self.partial_world.clone();
        let mut should_update = false;
        let entity = entity_mut.id();

        let absolute = self.absolute;
        entity_mut.world_scope(|ecs| {
            as_system::<(Commands, EntityUpdateQuery)>(ecs, |(mut commands, query)| {
                let gate = if absolute {
                    resync_entity_update
                } else {
                    should_apply_entity_update
                };
                should_update = gate(&mut commands, &mut partial_world.write(), entity, query);
            });
        });

        if should_update {
            (self.update)(&mut entity_mut);
        }
    }
}

/// A system that logs a warning if an entity has both [`UpdatesReceived`]
/// and [`LocalEntity`].
pub fn debug_detect_updates_received_on_local_entities(
    query: Query<Entity, (With<LocalEntity>, With<UpdatesReceived>)>,
) {
    for entity in &query {
        warn!("Entity {entity:?} has both LocalEntity and UpdatesReceived");
    }
}
