use alloc::vec;
use alloc::vec::Vec;

use crate::serialization::lz4_snapshot::{SnapshotError, SnapshotReader, SnapshotWriter};

pub const INVALID_ENTITY_ID: u32 = 0;
pub const DEFAULT_MAX_DENSE_ENTITIES: u32 = 2_048;
pub const DEFAULT_MAX_SPARSE_ENTITY_ID: u32 = 65_536;
const SPARSE_ABSENT: u16 = u16::MAX;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SparseSetError {
    InvalidZeroEntityId,
    EntityIdOutOfSparseBounds { entity_id: u32, max_sparse_id: u32 },
    DenseCapacityExhausted { capacity: u32 },
}

pub trait SnapshotSerialize: Copy + Default {
    fn write_to_snapshot(&self, writer: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError>;
    fn read_from_snapshot(reader: &mut SnapshotReader<'_>) -> Result<Self, SnapshotError>;
}

/// Pre-allocated deterministic `SparseSet<T>` maintaining **strictly ascending `EntityId` dense order**
/// with `O(1)` lookup by `EntityId` and **`0` heap allocations** across `insert`, `remove`, `clear`,
/// and `Lz4Snapshot` save/reload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SparseSet<T: Copy + Default> {
    sparse: Vec<u16>,
    dense_ids: Vec<u32>,
    dense_values: Vec<T>,
    count: u32,
    max_dense: u32,
    max_sparse_id: u32,
}

impl<T: Copy + Default> SparseSet<T> {
    pub fn new(max_dense: u32, max_sparse_id: u32) -> Self {
        assert!(
            max_dense > 0 && max_dense < (SPARSE_ABSENT as u32),
            "max_dense must lie in 1..65535"
        );
        assert!(max_sparse_id >= 2, "max_sparse_id must be >= 2");
        Self {
            sparse: vec![SPARSE_ABSENT; max_sparse_id as usize],
            dense_ids: vec![INVALID_ENTITY_ID; max_dense as usize],
            dense_values: vec![T::default(); max_dense as usize],
            count: 0,
            max_dense,
            max_sparse_id,
        }
    }

    pub fn with_default_capacities() -> Self {
        Self::new(DEFAULT_MAX_DENSE_ENTITIES, DEFAULT_MAX_SPARSE_ENTITY_ID)
    }

    pub const fn len(&self) -> u32 {
        self.count
    }

    pub const fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub const fn capacity(&self) -> u32 {
        self.max_dense
    }

    pub const fn max_sparse_id(&self) -> u32 {
        self.max_sparse_id
    }

    pub fn clear(&mut self) {
        let mut i: u32 = 0;
        while i < self.count {
            let eid = self.dense_ids[i as usize];
            if eid < self.max_sparse_id {
                self.sparse[eid as usize] = SPARSE_ABSENT;
            }
            self.dense_ids[i as usize] = INVALID_ENTITY_ID;
            i += 1;
        }
        self.count = 0;
    }

    pub fn contains(&self, entity_id: u32) -> bool {
        if entity_id == INVALID_ENTITY_ID || entity_id >= self.max_sparse_id {
            return false;
        }
        self.sparse[entity_id as usize] != SPARSE_ABSENT
    }

    pub fn dense_index_of(&self, entity_id: u32) -> Option<u32> {
        if entity_id == INVALID_ENTITY_ID || entity_id >= self.max_sparse_id {
            return None;
        }
        let idx = self.sparse[entity_id as usize];
        if idx == SPARSE_ABSENT {
            None
        } else {
            Some(idx as u32)
        }
    }

    pub fn get(&self, entity_id: u32) -> Option<&T> {
        let idx = self.dense_index_of(entity_id)?;
        Some(&self.dense_values[idx as usize])
    }

    pub fn get_mut(&mut self, entity_id: u32) -> Option<&mut T> {
        let idx = self.dense_index_of(entity_id)?;
        Some(&mut self.dense_values[idx as usize])
    }

    /// Dense values slice guaranteed to be sorted in strictly ascending `EntityId` order.
    pub fn as_slice(&self) -> &[T] {
        &self.dense_values[0..self.count as usize]
    }

    /// Mutable dense values slice guaranteed to be sorted in strictly ascending `EntityId` order.
    pub fn as_mut_slice(&mut self) -> &mut [T] {
        &mut self.dense_values[0..self.count as usize]
    }

    /// Dense `EntityId` slice aligned 1:1 with `as_slice()`.
    pub fn ids_slice(&self) -> &[u32] {
        &self.dense_ids[0..self.count as usize]
    }

    pub fn get_by_dense_index(&self, dense_idx: u32) -> Option<(u32, &T)> {
        if dense_idx >= self.count {
            return None;
        }
        Some((
            self.dense_ids[dense_idx as usize],
            &self.dense_values[dense_idx as usize],
        ))
    }

    pub fn get_by_dense_index_mut(&mut self, dense_idx: u32) -> Option<(u32, &mut T)> {
        if dense_idx >= self.count {
            return None;
        }
        Some((
            self.dense_ids[dense_idx as usize],
            &mut self.dense_values[dense_idx as usize],
        ))
    }

    /// Inserts or replaces `entity_id` while preserving strictly ascending `EntityId` dense order
    /// with `0` heap allocations.
    pub fn insert(&mut self, entity_id: u32, value: T) -> Result<Option<T>, SparseSetError> {
        if entity_id == INVALID_ENTITY_ID {
            return Err(SparseSetError::InvalidZeroEntityId);
        }
        if entity_id >= self.max_sparse_id {
            return Err(SparseSetError::EntityIdOutOfSparseBounds {
                entity_id,
                max_sparse_id: self.max_sparse_id,
            });
        }

        let existing = self.sparse[entity_id as usize];
        if existing != SPARSE_ABSENT {
            let prev = self.dense_values[existing as usize];
            self.dense_values[existing as usize] = value;
            return Ok(Some(prev));
        }

        if self.count >= self.max_dense {
            return Err(SparseSetError::DenseCapacityExhausted {
                capacity: self.max_dense,
            });
        }

        // Fast O(1) append path when entity_id > highest existing EntityId
        let insert_pos: u32 =
            if self.count == 0 || entity_id > self.dense_ids[(self.count - 1) as usize] {
                self.count
            } else {
                // Binary search exact sorted insertion index in dense_ids[0..count]
                let mut lo: u32 = 0;
                let mut hi: u32 = self.count;
                while lo < hi {
                    let mid = lo + (hi - lo) / 2;
                    if self.dense_ids[mid as usize] < entity_id {
                        lo = mid + 1;
                    } else {
                        hi = mid;
                    }
                }
                // Shift elements [lo..count) right by 1 and update sparse pointers
                let mut cursor = self.count;
                while cursor > lo {
                    let src_idx = cursor - 1;
                    let moved_id = self.dense_ids[src_idx as usize];
                    self.dense_ids[cursor as usize] = moved_id;
                    self.dense_values[cursor as usize] = self.dense_values[src_idx as usize];
                    self.sparse[moved_id as usize] = cursor as u16;
                    cursor -= 1;
                }
                lo
            };

        self.dense_ids[insert_pos as usize] = entity_id;
        self.dense_values[insert_pos as usize] = value;
        self.sparse[entity_id as usize] = insert_pos as u16;
        self.count += 1;
        Ok(None)
    }

    /// Removes `entity_id` while maintaining strictly ascending `EntityId` dense order (`0` heap allocs).
    pub fn remove(&mut self, entity_id: u32) -> Option<T> {
        let remove_idx = self.dense_index_of(entity_id)?;
        let removed_val = self.dense_values[remove_idx as usize];
        self.sparse[entity_id as usize] = SPARSE_ABSENT;

        let last_idx = self.count - 1;
        let mut cur = remove_idx;
        while cur < last_idx {
            let next = cur + 1;
            let moved_id = self.dense_ids[next as usize];
            self.dense_ids[cur as usize] = moved_id;
            self.dense_values[cur as usize] = self.dense_values[next as usize];
            self.sparse[moved_id as usize] = cur as u16;
            cur += 1;
        }
        self.dense_ids[last_idx as usize] = INVALID_ENTITY_ID;
        self.dense_values[last_idx as usize] = T::default();
        self.count = last_idx;
        Some(removed_val)
    }
}

impl<T: SnapshotSerialize> SparseSet<T> {
    pub fn write_snapshot(&self, writer: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        writer.write_u32_le(self.count)?;
        let mut i: u32 = 0;
        while i < self.count {
            writer.write_u32_le(self.dense_ids[i as usize])?;
            self.dense_values[i as usize].write_to_snapshot(writer)?;
            i += 1;
        }
        Ok(())
    }

    pub fn read_snapshot(&mut self, reader: &mut SnapshotReader<'_>) -> Result<(), SnapshotError> {
        let new_count = reader.read_u32_le()?;
        if new_count > self.max_dense {
            return Err(SnapshotError::InvalidData);
        }
        self.clear();
        let mut prev_id: u32 = INVALID_ENTITY_ID;
        let mut i: u32 = 0;
        while i < new_count {
            let eid = reader.read_u32_le()?;
            if eid <= prev_id || eid >= self.max_sparse_id {
                return Err(SnapshotError::InvalidData);
            }
            let val = T::read_from_snapshot(reader)?;
            self.dense_ids[i as usize] = eid;
            self.dense_values[i as usize] = val;
            self.sparse[eid as usize] = i as u16;
            prev_id = eid;
            i += 1;
        }
        self.count = new_count;
        Ok(())
    }
}
