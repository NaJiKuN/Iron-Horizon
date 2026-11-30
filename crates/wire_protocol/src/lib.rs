#![no_std]
#![forbid(unsafe_code)]
#![deny(
    clippy::float_arithmetic,
    clippy::float_cmp,
    clippy::float_cmp_const,
    clippy::lossy_float_literal
)]

pub const MAX_PLAYER_TURN_COMMANDS: u32 = 16;
pub const MAX_PLAYER_TURN_BYTES: u32 = 2048;
pub const MAX_SELECTION_UNIT_IDS: u16 = 200;
pub const MAX_BATCH_UNIT_IDS_CAPACITY: u32 = 512;
pub const TURN_BATCH_HEADER_BYTES: u32 = 8;
pub const TURN_BATCH_MAGIC: u16 = 0x4849; // "IH" in Little-Endian

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum CommandOpcode {
    #[default]
    NoOp = 0,
    Move = 1,
    AttackMove = 2,
    AttackEntity = 3,
    AttackGhostFootprint = 4,
    AttackGround = 5,
    DrawFormation = 6,
    Stop = 7,
    SetStance = 8,
    RetreatToRepair = 9,
    InteractTarget = 10,
    Evacuate = 11,
    UseUnitAbility = 12,
    ToggleEmcon = 13,
    ToggleOvercharge = 14,
    DeployOrPackMcr = 15,
    PlaceScaffold = 16,
    CancelScaffold = 17,
    SellStructure = 18,
    EnqueueOrCancelUnit = 19,
    SetRallyPoint = 20,
    BuyBuildingUpgrade = 21,
    ResearchDoctrine = 22,
    CastGeneralPower = 23,
    LaunchSuperweapon = 24,
    TacticalPing = 25,
    PauseOrResume = 26,
    Surrender = 27,
    PauseProduction = 28,
    UnlockGeneralPower = 29,
}
const _: () = assert!(core::mem::size_of::<CommandOpcode>() == 1);

impl CommandOpcode {
    pub const COUNT: u8 = 30;

    pub const ALL: [Self; 30] = [
        Self::NoOp,
        Self::Move,
        Self::AttackMove,
        Self::AttackEntity,
        Self::AttackGhostFootprint,
        Self::AttackGround,
        Self::DrawFormation,
        Self::Stop,
        Self::SetStance,
        Self::RetreatToRepair,
        Self::InteractTarget,
        Self::Evacuate,
        Self::UseUnitAbility,
        Self::ToggleEmcon,
        Self::ToggleOvercharge,
        Self::DeployOrPackMcr,
        Self::PlaceScaffold,
        Self::CancelScaffold,
        Self::SellStructure,
        Self::EnqueueOrCancelUnit,
        Self::SetRallyPoint,
        Self::BuyBuildingUpgrade,
        Self::ResearchDoctrine,
        Self::CastGeneralPower,
        Self::LaunchSuperweapon,
        Self::TacticalPing,
        Self::PauseOrResume,
        Self::Surrender,
        Self::PauseProduction,
        Self::UnlockGeneralPower,
    ];

    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::NoOp),
            1 => Some(Self::Move),
            2 => Some(Self::AttackMove),
            3 => Some(Self::AttackEntity),
            4 => Some(Self::AttackGhostFootprint),
            5 => Some(Self::AttackGround),
            6 => Some(Self::DrawFormation),
            7 => Some(Self::Stop),
            8 => Some(Self::SetStance),
            9 => Some(Self::RetreatToRepair),
            10 => Some(Self::InteractTarget),
            11 => Some(Self::Evacuate),
            12 => Some(Self::UseUnitAbility),
            13 => Some(Self::ToggleEmcon),
            14 => Some(Self::ToggleOvercharge),
            15 => Some(Self::DeployOrPackMcr),
            16 => Some(Self::PlaceScaffold),
            17 => Some(Self::CancelScaffold),
            18 => Some(Self::SellStructure),
            19 => Some(Self::EnqueueOrCancelUnit),
            20 => Some(Self::SetRallyPoint),
            21 => Some(Self::BuyBuildingUpgrade),
            22 => Some(Self::ResearchDoctrine),
            23 => Some(Self::CastGeneralPower),
            24 => Some(Self::LaunchSuperweapon),
            25 => Some(Self::TacticalPing),
            26 => Some(Self::PauseOrResume),
            27 => Some(Self::Surrender),
            28 => Some(Self::PauseProduction),
            29 => Some(Self::UnlockGeneralPower),
            _ => None,
        }
    }

    pub const fn as_u8(self) -> u8 {
        self as u8
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandHeader {
    pub turn_id: u32,
    pub player_slot: u8,
    pub opcode: CommandOpcode,
    pub flags: u16,
    pub primary_id: u32,
    pub target_entity_id: u32,
    pub target_x_cm: i32,
    pub target_y_cm: i32,
    pub aux_x_cm: i32,
    pub aux_y_cm: i32,
    pub sel_count: u16,
    pub reserved: u16,
}
const _: () = assert!(core::mem::size_of::<CommandHeader>() == 36);

impl CommandHeader {
    pub const WIRE_BYTES: u32 = 36;

    pub fn to_le_bytes(&self) -> [u8; 36] {
        let mut out = [0_u8; 36];
        out[0..4].copy_from_slice(&self.turn_id.to_le_bytes());
        out[4] = self.player_slot;
        out[5] = self.opcode as u8;
        out[6..8].copy_from_slice(&self.flags.to_le_bytes());
        out[8..12].copy_from_slice(&self.primary_id.to_le_bytes());
        out[12..16].copy_from_slice(&self.target_entity_id.to_le_bytes());
        out[16..20].copy_from_slice(&self.target_x_cm.to_le_bytes());
        out[20..24].copy_from_slice(&self.target_y_cm.to_le_bytes());
        out[24..28].copy_from_slice(&self.aux_x_cm.to_le_bytes());
        out[28..32].copy_from_slice(&self.aux_y_cm.to_le_bytes());
        out[32..34].copy_from_slice(&self.sel_count.to_le_bytes());
        out[34..36].copy_from_slice(&self.reserved.to_le_bytes());
        out
    }

    pub fn from_le_bytes(buf: &[u8; 36]) -> Option<Self> {
        let opcode = CommandOpcode::from_u8(buf[5])?;
        let sel_count = u16::from_le_bytes([buf[32], buf[33]]);
        if sel_count > MAX_SELECTION_UNIT_IDS {
            return None;
        }
        Some(Self {
            turn_id: u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]),
            player_slot: buf[4],
            opcode,
            flags: u16::from_le_bytes([buf[6], buf[7]]),
            primary_id: u32::from_le_bytes([buf[8], buf[9], buf[10], buf[11]]),
            target_entity_id: u32::from_le_bytes([buf[12], buf[13], buf[14], buf[15]]),
            target_x_cm: i32::from_le_bytes([buf[16], buf[17], buf[18], buf[19]]),
            target_y_cm: i32::from_le_bytes([buf[20], buf[21], buf[22], buf[23]]),
            aux_x_cm: i32::from_le_bytes([buf[24], buf[25], buf[26], buf[27]]),
            aux_y_cm: i32::from_le_bytes([buf[28], buf[29], buf[30], buf[31]]),
            sel_count,
            reserved: u16::from_le_bytes([buf[34], buf[35]]),
        })
    }

    pub const fn wire_byte_len(&self) -> Option<u32> {
        if self.sel_count > MAX_SELECTION_UNIT_IDS {
            return None;
        }
        Some(Self::WIRE_BYTES + (self.sel_count as u32) * 4)
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct LockstepCommandView<'a> {
    pub hdr: CommandHeader,
    pub unit_ids: &'a [u32],
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WireProtocolError {
    TooManyTurnCommands {
        count: u32,
    },
    TurnBytesExceeded {
        byte_len: u32,
    },
    OutputBufferTooSmall {
        required: u32,
        available: u32,
    },
    SelectionCountMismatch {
        header_sel_count: u16,
        slice_len: u32,
    },
    SelectionCountExceeded {
        count: u16,
    },
    InvalidBatchMagic {
        found: u16,
    },
    TruncatedInput {
        offset: u32,
        needed: u32,
        available: u32,
    },
    InvalidCommandHeader {
        index: u32,
    },
    TurnOrPlayerMismatch {
        index: u32,
    },
    TrailingBytes {
        remaining: u32,
    },
    UnitIdScratchExhausted,
}

pub fn encode_command_le(
    cmd: &LockstepCommandView<'_>,
    dst: &mut [u8],
) -> Result<u32, WireProtocolError> {
    if cmd.hdr.sel_count > MAX_SELECTION_UNIT_IDS {
        return Err(WireProtocolError::SelectionCountExceeded {
            count: cmd.hdr.sel_count,
        });
    }
    let slice_len = cmd.unit_ids.len() as u32;
    if slice_len != (cmd.hdr.sel_count as u32) {
        return Err(WireProtocolError::SelectionCountMismatch {
            header_sel_count: cmd.hdr.sel_count,
            slice_len,
        });
    }
    let total_bytes = CommandHeader::WIRE_BYTES + slice_len * 4;
    let avail = dst.len() as u32;
    if avail < total_bytes {
        return Err(WireProtocolError::OutputBufferTooSmall {
            required: total_bytes,
            available: avail,
        });
    }

    let hdr_bytes = cmd.hdr.to_le_bytes();
    dst[0..36].copy_from_slice(&hdr_bytes);

    let mut pos: u32 = CommandHeader::WIRE_BYTES;
    let mut i: u32 = 0;
    while i < slice_len {
        let id_bytes = cmd.unit_ids[i as usize].to_le_bytes();
        let end = pos + 4;
        dst[pos as usize..end as usize].copy_from_slice(&id_bytes);
        pos = end;
        i += 1;
    }
    Ok(total_bytes)
}

pub fn decode_command_le<'a>(
    src: &[u8],
    unit_id_out: &'a mut [u32],
) -> Result<(LockstepCommandView<'a>, u32), WireProtocolError> {
    let avail = src.len() as u32;
    if avail < CommandHeader::WIRE_BYTES {
        return Err(WireProtocolError::TruncatedInput {
            offset: 0,
            needed: CommandHeader::WIRE_BYTES,
            available: avail,
        });
    }

    let mut hdr_buf = [0_u8; 36];
    hdr_buf.copy_from_slice(&src[0..36]);
    let hdr = CommandHeader::from_le_bytes(&hdr_buf)
        .ok_or(WireProtocolError::InvalidCommandHeader { index: 0 })?;

    let count = hdr.sel_count as u32;
    let total_bytes = CommandHeader::WIRE_BYTES + count * 4;
    if avail < total_bytes {
        return Err(WireProtocolError::TruncatedInput {
            offset: CommandHeader::WIRE_BYTES,
            needed: count * 4,
            available: avail - CommandHeader::WIRE_BYTES,
        });
    }
    if (unit_id_out.len() as u32) < count {
        return Err(WireProtocolError::UnitIdScratchExhausted);
    }

    let mut pos: u32 = CommandHeader::WIRE_BYTES;
    let mut i: u32 = 0;
    while i < count {
        let b0 = src[pos as usize];
        let b1 = src[(pos + 1) as usize];
        let b2 = src[(pos + 2) as usize];
        let b3 = src[(pos + 3) as usize];
        unit_id_out[i as usize] = u32::from_le_bytes([b0, b1, b2, b3]);
        pos += 4;
        i += 1;
    }

    Ok((
        LockstepCommandView {
            hdr,
            unit_ids: &unit_id_out[0..count as usize],
        },
        total_bytes,
    ))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedPlayerTurnBatch {
    turn_id: u32,
    player_slot: u8,
    cmd_count: u8,
    headers: [CommandHeader; 16],
    unit_id_offsets: [u16; 17],
    unit_ids: [u32; 512],
}

impl Default for DecodedPlayerTurnBatch {
    fn default() -> Self {
        Self::new()
    }
}

impl DecodedPlayerTurnBatch {
    pub const fn new() -> Self {
        Self {
            turn_id: 0,
            player_slot: 0,
            cmd_count: 0,
            headers: [CommandHeader {
                turn_id: 0,
                player_slot: 0,
                opcode: CommandOpcode::NoOp,
                flags: 0,
                primary_id: 0,
                target_entity_id: 0,
                target_x_cm: 0,
                target_y_cm: 0,
                aux_x_cm: 0,
                aux_y_cm: 0,
                sel_count: 0,
                reserved: 0,
            }; 16],
            unit_id_offsets: [0; 17],
            unit_ids: [0; 512],
        }
    }

    pub const fn turn_id(&self) -> u32 {
        self.turn_id
    }

    pub const fn player_slot(&self) -> u8 {
        self.player_slot
    }

    pub const fn command_count(&self) -> u8 {
        self.cmd_count
    }

    pub fn command_at(&self, idx: u32) -> Option<LockstepCommandView<'_>> {
        if idx >= (self.cmd_count as u32) {
            return None;
        }
        let start = self.unit_id_offsets[idx as usize] as u32;
        let end = self.unit_id_offsets[(idx + 1) as usize] as u32;
        Some(LockstepCommandView {
            hdr: self.headers[idx as usize],
            unit_ids: &self.unit_ids[start as usize..end as usize],
        })
    }

    pub fn populate_views<'a, 'b>(
        &'a self,
        out_views: &'b mut [LockstepCommandView<'a>; 16],
    ) -> &'b [LockstepCommandView<'a>] {
        let count = self.cmd_count as u32;
        let mut i: u32 = 0;
        while i < count {
            let start = self.unit_id_offsets[i as usize] as u32;
            let end = self.unit_id_offsets[(i + 1) as usize] as u32;
            out_views[i as usize] = LockstepCommandView {
                hdr: self.headers[i as usize],
                unit_ids: &self.unit_ids[start as usize..end as usize],
            };
            i += 1;
        }
        &out_views[0..count as usize]
    }
}

pub fn encode_player_turn_le(
    turn_id: u32,
    player_slot: u8,
    cmds: &[LockstepCommandView<'_>],
    dst: &mut [u8],
) -> Result<u32, WireProtocolError> {
    let cmd_count = cmds.len() as u32;
    if cmd_count > MAX_PLAYER_TURN_COMMANDS {
        return Err(WireProtocolError::TooManyTurnCommands { count: cmd_count });
    }

    let mut total_bytes: u32 = TURN_BATCH_HEADER_BYTES;
    let mut i: u32 = 0;
    while i < cmd_count {
        let cmd = &cmds[i as usize];
        if cmd.hdr.turn_id != turn_id || cmd.hdr.player_slot != player_slot {
            return Err(WireProtocolError::TurnOrPlayerMismatch { index: i });
        }
        if cmd.hdr.sel_count > MAX_SELECTION_UNIT_IDS {
            return Err(WireProtocolError::SelectionCountExceeded {
                count: cmd.hdr.sel_count,
            });
        }
        let slice_len = cmd.unit_ids.len() as u32;
        if slice_len != (cmd.hdr.sel_count as u32) {
            return Err(WireProtocolError::SelectionCountMismatch {
                header_sel_count: cmd.hdr.sel_count,
                slice_len,
            });
        }
        total_bytes += CommandHeader::WIRE_BYTES + slice_len * 4;
        if total_bytes > MAX_PLAYER_TURN_BYTES {
            return Err(WireProtocolError::TurnBytesExceeded {
                byte_len: total_bytes,
            });
        }
        i += 1;
    }

    let avail = dst.len() as u32;
    if avail < total_bytes {
        return Err(WireProtocolError::OutputBufferTooSmall {
            required: total_bytes,
            available: avail,
        });
    }

    dst[0..2].copy_from_slice(&TURN_BATCH_MAGIC.to_le_bytes());
    dst[2] = player_slot;
    dst[3] = cmd_count as u8;
    dst[4..8].copy_from_slice(&turn_id.to_le_bytes());

    let mut offset: u32 = TURN_BATCH_HEADER_BYTES;
    let mut idx: u32 = 0;
    while idx < cmd_count {
        let written = encode_command_le(
            &cmds[idx as usize],
            &mut dst[offset as usize..total_bytes as usize],
        )?;
        offset += written;
        idx += 1;
    }

    Ok(offset)
}

pub fn decode_player_turn_le(
    src: &[u8],
    out: &mut DecodedPlayerTurnBatch,
) -> Result<u8, WireProtocolError> {
    let total_len = src.len() as u32;
    if total_len > MAX_PLAYER_TURN_BYTES {
        return Err(WireProtocolError::TurnBytesExceeded {
            byte_len: total_len,
        });
    }
    if total_len < TURN_BATCH_HEADER_BYTES {
        return Err(WireProtocolError::TruncatedInput {
            offset: 0,
            needed: TURN_BATCH_HEADER_BYTES,
            available: total_len,
        });
    }

    let magic = u16::from_le_bytes([src[0], src[1]]);
    if magic != TURN_BATCH_MAGIC {
        return Err(WireProtocolError::InvalidBatchMagic { found: magic });
    }
    let player_slot = src[2];
    let cmd_count = src[3] as u32;
    if cmd_count > MAX_PLAYER_TURN_COMMANDS {
        return Err(WireProtocolError::TooManyTurnCommands { count: cmd_count });
    }
    let turn_id = u32::from_le_bytes([src[4], src[5], src[6], src[7]]);

    out.turn_id = turn_id;
    out.player_slot = player_slot;
    out.cmd_count = 0;
    out.unit_id_offsets[0] = 0;

    let mut offset: u32 = TURN_BATCH_HEADER_BYTES;
    let mut id_cursor: u32 = 0;
    let mut idx: u32 = 0;

    while idx < cmd_count {
        if total_len - offset < CommandHeader::WIRE_BYTES {
            return Err(WireProtocolError::TruncatedInput {
                offset,
                needed: CommandHeader::WIRE_BYTES,
                available: total_len - offset,
            });
        }
        let hdr_end = offset + CommandHeader::WIRE_BYTES;
        let mut hdr_buf = [0_u8; 36];
        hdr_buf.copy_from_slice(&src[offset as usize..hdr_end as usize]);
        let hdr = CommandHeader::from_le_bytes(&hdr_buf)
            .ok_or(WireProtocolError::InvalidCommandHeader { index: idx })?;
        if hdr.turn_id != turn_id || hdr.player_slot != player_slot {
            return Err(WireProtocolError::TurnOrPlayerMismatch { index: idx });
        }

        offset = hdr_end;
        let sel_count = hdr.sel_count as u32;
        let ids_bytes = sel_count * 4;
        if total_len - offset < ids_bytes {
            return Err(WireProtocolError::TruncatedInput {
                offset,
                needed: ids_bytes,
                available: total_len - offset,
            });
        }
        if id_cursor + sel_count > MAX_BATCH_UNIT_IDS_CAPACITY {
            return Err(WireProtocolError::UnitIdScratchExhausted);
        }

        let mut j: u32 = 0;
        while j < sel_count {
            let b0 = src[offset as usize];
            let b1 = src[(offset + 1) as usize];
            let b2 = src[(offset + 2) as usize];
            let b3 = src[(offset + 3) as usize];
            out.unit_ids[(id_cursor + j) as usize] = u32::from_le_bytes([b0, b1, b2, b3]);
            offset += 4;
            j += 1;
        }

        id_cursor += sel_count;
        out.headers[idx as usize] = hdr;
        out.unit_id_offsets[(idx + 1) as usize] = id_cursor as u16;
        idx += 1;
    }

    if offset != total_len {
        return Err(WireProtocolError::TrailingBytes {
            remaining: total_len - offset,
        });
    }

    out.cmd_count = cmd_count as u8;
    Ok(out.cmd_count)
}
