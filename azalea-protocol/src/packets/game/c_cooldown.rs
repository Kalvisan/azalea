use azalea_buf::AzBuf;
use azalea_protocol_macros::ClientboundGamePacket;
use azalea_registry::identifier::Identifier;

#[derive(AzBuf, ClientboundGamePacket, Clone, Debug, PartialEq)]
pub struct ClientboundCooldown {
    pub cooldown_group: Identifier,
    #[var]
    pub duration: u32,
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn reads_group_and_variable_duration() {
        let payload = b"\x10minecraft:shield\x96\x01";
        let mut reader = Cursor::new(payload.as_slice());

        let packet = ClientboundCooldown::azalea_read(&mut reader).unwrap();
        assert_eq!(packet.cooldown_group, Identifier::new("minecraft:shield"));
        assert_eq!(packet.duration, 150);
        assert_eq!(reader.position() as usize, payload.len());
    }
}
