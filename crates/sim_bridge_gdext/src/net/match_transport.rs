use std::collections::BTreeMap;

use wire_protocol::{
    CommandHeader, DecodedPlayerTurnBatch, LockstepCommandView, MAX_PLAYER_TURN_BYTES,
    MAX_PLAYER_TURN_COMMANDS, MAX_SELECTION_UNIT_IDS, WireProtocolError, decode_player_turn_le,
    encode_player_turn_le,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueuedPlayerCommand {
    pub header: CommandHeader,
    pub unit_ids: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransportError {
    Wire(WireProtocolError),
    InvalidPlayerSlot(u8),
    TurnAlreadyCommitted { requested_turn: u32, next_turn: u32 },
}

impl From<WireProtocolError> for TransportError {
    fn from(value: WireProtocolError) -> Self {
        Self::Wire(value)
    }
}

/// Transport boundary living strictly inside `crates/sim_bridge_gdext/src/net/` (`AGENTS.md` §1 — NEVER inside `core_sim`).
pub trait MatchTransport {
    fn active_player_count(&self) -> u8;
    fn input_delay_ticks(&self) -> u32;
    fn enqueue_local_command(
        &mut self,
        current_sim_tick: u32,
        header: CommandHeader,
        unit_ids: &[u32],
    ) -> Result<u32, TransportError>;
    fn poll_ready_turn(
        &mut self,
        turn_id: u32,
        out_batches: &mut [DecodedPlayerTurnBatch; 8],
    ) -> Option<u8>;
}

/// Deterministic `LocalLoopback` transport for `M03` Desktop Vertical Slice & offline skirmishes.
/// Exercises the exact `36B` Little-Endian wire codec (`encode_player_turn_le` / `decode_player_turn_le`)
/// on every turn so single-player & smoke harnesses validate wire framing identically to `M05` Lockstep.
pub struct LocalLoopbackTransport {
    active_players: u8,
    input_delay_ticks: u32,
    pending_by_turn_slot: BTreeMap<(u32, u8), Vec<QueuedPlayerCommand>>,
    wire_encode_scratch: [u8; MAX_PLAYER_TURN_BYTES as usize],
}

impl LocalLoopbackTransport {
    pub fn new(active_players: u8, input_delay_ticks: u32) -> Self {
        Self {
            active_players: active_players.clamp(1, 8),
            input_delay_ticks,
            pending_by_turn_slot: BTreeMap::new(),
            wire_encode_scratch: [0_u8; MAX_PLAYER_TURN_BYTES as usize],
        }
    }

    pub fn clear(&mut self) {
        self.pending_by_turn_slot.clear();
    }
}

impl MatchTransport for LocalLoopbackTransport {
    fn active_player_count(&self) -> u8 {
        self.active_players
    }

    fn input_delay_ticks(&self) -> u32 {
        self.input_delay_ticks
    }

    fn enqueue_local_command(
        &mut self,
        current_sim_tick: u32,
        mut header: CommandHeader,
        unit_ids: &[u32],
    ) -> Result<u32, TransportError> {
        if header.player_slot >= self.active_players {
            return Err(TransportError::InvalidPlayerSlot(header.player_slot));
        }
        if unit_ids.len() > (MAX_SELECTION_UNIT_IDS as usize) {
            return Err(TransportError::Wire(
                WireProtocolError::SelectionCountExceeded {
                    count: unit_ids.len() as u16,
                },
            ));
        }

        let target_turn = if header.turn_id >= current_sim_tick {
            header.turn_id
        } else {
            current_sim_tick.saturating_add(self.input_delay_ticks)
        };
        if target_turn < current_sim_tick {
            return Err(TransportError::TurnAlreadyCommitted {
                requested_turn: target_turn,
                next_turn: current_sim_tick,
            });
        }

        header.turn_id = target_turn;
        header.sel_count = unit_ids.len() as u16;

        let slot_queue = self
            .pending_by_turn_slot
            .entry((target_turn, header.player_slot))
            .or_default();

        if slot_queue.len() >= (MAX_PLAYER_TURN_COMMANDS as usize) {
            return Err(TransportError::Wire(
                WireProtocolError::TooManyTurnCommands {
                    count: (slot_queue.len() + 1) as u32,
                },
            ));
        }

        // Validate combined turn byte cap immediately via wire_protocol::encode_player_turn_le.
        let candidate = QueuedPlayerCommand {
            header,
            unit_ids: unit_ids.to_vec(),
        };
        let mut views = Vec::with_capacity(slot_queue.len() + 1);
        for existing in slot_queue.iter() {
            views.push(LockstepCommandView {
                hdr: existing.header,
                unit_ids: &existing.unit_ids,
            });
        }
        views.push(LockstepCommandView {
            hdr: candidate.header,
            unit_ids: &candidate.unit_ids,
        });
        let _encoded_len = encode_player_turn_le(
            target_turn,
            header.player_slot,
            &views,
            &mut self.wire_encode_scratch,
        )?;

        slot_queue.push(candidate);
        Ok(target_turn)
    }

    fn poll_ready_turn(
        &mut self,
        turn_id: u32,
        out_batches: &mut [DecodedPlayerTurnBatch; 8],
    ) -> Option<u8> {
        for slot in 0..self.active_players {
            let queued = self
                .pending_by_turn_slot
                .remove(&(turn_id, slot))
                .unwrap_or_default();

            let mut views = Vec::with_capacity(queued.len());
            for item in &queued {
                views.push(LockstepCommandView {
                    hdr: item.header,
                    unit_ids: &item.unit_ids,
                });
            }

            let written =
                encode_player_turn_le(turn_id, slot, &views, &mut self.wire_encode_scratch).ok()?;

            decode_player_turn_le(
                &self.wire_encode_scratch[..written as usize],
                &mut out_batches[slot as usize],
            )
            .ok()?;
        }
        Some(self.active_players)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wire_protocol::CommandOpcode;

    #[test]
    fn loopback_round_trips_commands_through_36b_le_wire_codec() {
        let mut transport = LocalLoopbackTransport::new(2, 1);
        let hdr = CommandHeader {
            turn_id: 0,
            player_slot: 0,
            opcode: CommandOpcode::Move,
            flags: 0,
            primary_id: 0,
            target_entity_id: 0,
            target_x_cm: 4_800,
            target_y_cm: 6_300,
            aux_x_cm: 0,
            aux_y_cm: 0,
            sel_count: 2,
            reserved: 0,
        };
        let scheduled = transport
            .enqueue_local_command(5, hdr, &[11, 19])
            .expect("enqueue succeeds");
        assert_eq!(scheduled, 6);

        let mut batches = std::array::from_fn(|_| DecodedPlayerTurnBatch::new());
        let count = transport
            .poll_ready_turn(6, &mut batches)
            .expect("turn 6 ready");
        assert_eq!(count, 2);
        assert_eq!(batches[0].command_count(), 1);
        assert_eq!(batches[1].command_count(), 0);

        let cmd0 = batches[0].command_at(0).expect("command 0");
        assert_eq!(cmd0.hdr.opcode, CommandOpcode::Move);
        assert_eq!(cmd0.hdr.target_x_cm, 4_800);
        assert_eq!(cmd0.hdr.target_y_cm, 6_300);
        assert_eq!(cmd0.unit_ids, &[11, 19]);
    }
}
