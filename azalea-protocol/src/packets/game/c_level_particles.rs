use azalea_buf::AzBuf;
use azalea_core::position::Vec3;
use azalea_entity::particle::Particle;
use azalea_protocol_macros::ClientboundGamePacket;

#[derive(AzBuf, ClientboundGamePacket, Clone, Debug, PartialEq)]
pub struct ClientboundLevelParticles {
    pub particle: Particle,
    pub override_limiter: bool,
    pub always_show: bool,
    pub pos: Vec3,
    pub x_dist: f32,
    pub y_dist: f32,
    pub z_dist: f32,
    pub x_max_speed: f32,
    pub y_max_speed: f32,
    pub z_max_speed: f32,
    #[var]
    pub count: u32,
    pub randomization_type: RandomizationType,
}

#[derive(AzBuf, Clone, Copy, Debug, PartialEq)]
pub enum RandomizationType {
    Default,
    Alternative,
    AlternativeWithSpeed,
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn reads_particle_before_flags_and_preserves_each_speed() {
        let mut bytes = vec![14, 1, 0];
        for coord in [1.0_f64, -2.0, 3.0] {
            bytes.extend(coord.to_be_bytes());
        }
        for value in [4.0_f32, 5.0, 6.0, -0.5, 0.25, 1.5] {
            bytes.extend(value.to_be_bytes());
        }
        bytes.extend([0x96, 0x01, 2]);
        let mut reader = Cursor::new(bytes.as_slice());
        let packet = ClientboundLevelParticles::azalea_read(&mut reader).unwrap();
        assert_eq!(packet.particle, Particle::DamageIndicator);
        assert!(packet.override_limiter);
        assert!(!packet.always_show);
        assert_eq!(packet.pos, Vec3::new(1.0, -2.0, 3.0));
        assert_eq!(packet.x_max_speed, -0.5);
        assert_eq!(packet.y_max_speed, 0.25);
        assert_eq!(packet.z_max_speed, 1.5);
        assert_eq!(packet.count, 150);
        assert_eq!(
            packet.randomization_type,
            RandomizationType::AlternativeWithSpeed
        );
        assert_eq!(reader.position() as usize, bytes.len());

        let mut encoded = Vec::new();
        packet.azalea_write(&mut encoded).unwrap();
        assert_eq!(encoded, bytes);
    }
}
