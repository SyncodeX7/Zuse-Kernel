use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ptr::null_mut;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use crate::disk;
use crate::sync::SpinLock;

pub type NodeRef = Arc<SpinLock<Node>>;

static ROOT: AtomicPtr<FileSystem> = AtomicPtr::new(null_mut());

const FS_BLOCK_SIZE: usize = 4096;
const FS_BLOCK_SECTORS: u64 = 8;
const FS_VERSION: u32 = 1;
const FS_MAGIC: [u8; 8] = *b"ZUSEFS01";
const RECORD_MAGIC: [u8; 8] = *b"ZUSELOG1";
const RECORD_HEADER: usize = 32;
const RECORD_MKDIR: u32 = 1;
const RECORD_PUT: u32 = 2;
const RECORD_WRITE: u32 = 3;
const RECORD_TRUNCATE: u32 = 4;
const RECORD_REMOVE: u32 = 5;
const RECORD_TRUNCATE_TO: u32 = 6;
const MAX_PATH_LEN: usize = 4096;
const MAX_FILE_SIZE: usize = 8 * 1024 * 1024;
const MAX_RECORD_PAYLOAD: usize = MAX_FILE_SIZE + MAX_PATH_LEN + 16;
const LINUX_FILESYSTEM_GUID: [u8; 16] = [
    0xaf, 0x3d, 0xc6, 0x0f, 0x83, 0x84, 0x72, 0x47, 0x8e, 0x79, 0x3d, 0x69, 0xd8, 0x47, 0x7d, 0xe4,
];

pub fn install(fs: &'static FileSystem) {
    ROOT.store(
        fs as *const FileSystem as *mut FileSystem,
        Ordering::Release,
    );
}

pub fn get() -> Option<&'static FileSystem> {
    let pointer = ROOT.load(Ordering::Acquire);
    if pointer.is_null() {
        None
    } else {
        Some(unsafe { &*pointer })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Dir,
}

pub enum MountStatus {
    Memory,
    Formatted,
    Mounted(usize),
}

enum Data {
    Owned(Vec<u8>),
    Static(&'static [u8]),
}

impl Data {
    fn as_slice(&self) -> &[u8] {
        match self {
            Data::Owned(data) => data,
            Data::Static(data) => data,
        }
    }

    fn owned_mut(&mut self) -> Option<&mut Vec<u8>> {
        match self {
            Data::Owned(data) => Some(data),
            Data::Static(_) => None,
        }
    }

    fn owned_slice(&self) -> Option<&[u8]> {
        match self {
            Data::Owned(data) => Some(data),
            Data::Static(_) => None,
        }
    }
}

pub struct Node {
    kind: Kind,
    data: Data,
    children: BTreeMap<String, NodeRef>,
}

impl Node {
    pub fn kind(&self) -> Kind {
        self.kind
    }

    fn directory() -> Self {
        Self {
            kind: Kind::Dir,
            data: Data::Owned(Vec::new()),
            children: BTreeMap::new(),
        }
    }

    fn file(data: &[u8]) -> Self {
        Self::file_vec(data.to_vec())
    }

    fn file_vec(data: Vec<u8>) -> Self {
        Self {
            kind: Kind::File,
            data: Data::Owned(data),
            children: BTreeMap::new(),
        }
    }

    fn static_file(data: &'static [u8]) -> Self {
        Self {
            kind: Kind::File,
            data: Data::Static(data),
            children: BTreeMap::new(),
        }
    }

    pub fn size(&self) -> usize {
        self.data.as_slice().len()
    }

    pub fn owned(&self) -> bool {
        matches!(self.data, Data::Owned(_))
    }

    fn owned_slice(&self) -> Option<&[u8]> {
        self.data.owned_slice()
    }

    pub fn truncate(&mut self) {
        if let Some(data) = self.data.owned_mut() {
            data.clear();
        }
    }

    pub fn truncate_to(&mut self, length: usize) {
        if let Some(data) = self.data.owned_mut() {
            data.resize(length, 0);
        }
    }

    pub fn read_at(&self, offset: usize, out: &mut [u8]) -> usize {
        let data = self.data.as_slice();
        if offset >= data.len() {
            return 0;
        }
        let count = out.len().min(data.len() - offset);
        out[..count].copy_from_slice(&data[offset..offset + count]);
        count
    }

    pub fn write_at(&mut self, offset: usize, data: &[u8]) -> usize {
        if data.is_empty() {
            return 0;
        }
        let Some(target) = self.data.owned_mut() else {
            return 0;
        };
        let Some(end) = offset.checked_add(data.len()) else {
            return 0;
        };
        if end > target.len() {
            target.resize(end, 0);
        }
        target[offset..end].copy_from_slice(data);
        data.len()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Error {
    NotFound,
    NotDir,
    IsDir,
    Exists,
    NotEmpty,
    Invalid,
    NoSpace,
    Io,
}

impl Error {
    pub fn message(self) -> &'static str {
        match self {
            Error::NotFound => "no such file or directory",
            Error::NotDir => "not a directory",
            Error::IsDir => "is a directory",
            Error::Exists => "already exists",
            Error::NotEmpty => "directory not empty",
            Error::Invalid => "invalid path",
            Error::NoSpace => "no space left on device",
            Error::Io => "i/o error",
        }
    }
}

struct Storage {
    partition: u64,
    total_blocks: u64,
    slot_blocks: u64,
    active_slot: u32,
    used_blocks: u64,
    generation: u64,
}

impl Storage {
    fn slot_start(&self, slot: u32) -> u64 {
        1 + slot as u64 * self.slot_blocks
    }

    fn block_sector(&self, block: u64) -> u64 {
        self.partition + block * FS_BLOCK_SECTORS
    }

    fn read_block(&self, block: u64) -> Option<[u8; FS_BLOCK_SIZE]> {
        let mut buffer = [0u8; FS_BLOCK_SIZE];
        if disk::read_sectors(self.block_sector(block), &mut buffer) {
            Some(buffer)
        } else {
            None
        }
    }

    fn write_block(&self, block: u64, data: &[u8; FS_BLOCK_SIZE]) -> bool {
        disk::write_sectors(self.block_sector(block), data)
    }
}

struct StoredSuper {
    total_blocks: u64,
    active_slot: u32,
    generation: u64,
    used_blocks: u64,
}

pub struct FileSystem {
    root: NodeRef,
    storage: SpinLock<Option<Storage>>,
    recording: AtomicBool,
}

impl FileSystem {
    pub fn new() -> Self {
        let fs = Self {
            root: Arc::new(SpinLock::new(Node::directory())),
            storage: SpinLock::new(None),
            recording: AtomicBool::new(false),
        };

        let _ = fs.mkdir("/", "bin");
        let _ = fs.mkdir("/", "dev");
        let _ = fs.mkdir("/", "etc");
        let _ = fs.mkdir("/", "home");
        let _ = fs.mkdir("/", "tmp");
        let _ = fs.write(
            "/",
            "readme",
            b"welcome to zuse\nuser files are saved on disk\n",
        );

        fs
    }

    pub fn mount(&self) -> MountStatus {
        let Some((partition, sectors)) = find_partition() else {
            return MountStatus::Memory;
        };
        let actual_blocks = sectors / FS_BLOCK_SECTORS;
        if actual_blocks < 3 {
            return MountStatus::Memory;
        }

        let mut copies = [[0u8; 512]; 2];
        for (index, copy) in copies.iter_mut().enumerate() {
            if !disk::read_sectors(partition + index as u64, copy) {
                return MountStatus::Memory;
            }
        }

        let first = parse_superblock(&copies[0])
            .filter(|superblock| superblock.total_blocks <= actual_blocks);
        let second = parse_superblock(&copies[1])
            .filter(|superblock| superblock.total_blocks <= actual_blocks);
        let chosen = match (first, second) {
            (Some(a), Some(b)) => {
                if b.generation > a.generation {
                    Some(b)
                } else {
                    Some(a)
                }
            }
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };

        let Some(superblock) = chosen else {
            let slot_blocks = (actual_blocks - 1) / 2;
            if slot_blocks == 0 {
                return MountStatus::Memory;
            }
            let bytes = build_superblock(actual_blocks, 0, 0, 1);
            if !disk::write_sectors(partition, &bytes)
                || !disk::write_sectors(partition + 1, &bytes)
                || !disk::flush()
            {
                return MountStatus::Memory;
            }
            let storage = Storage {
                partition,
                total_blocks: actual_blocks,
                slot_blocks,
                active_slot: 0,
                used_blocks: 0,
                generation: 1,
            };
            *self.storage.lock() = Some(storage);
            return MountStatus::Formatted;
        };

        let slot_blocks = (superblock.total_blocks - 1) / 2;
        if slot_blocks == 0 {
            return MountStatus::Memory;
        }
        let mut storage = Storage {
            partition,
            total_blocks: superblock.total_blocks,
            slot_blocks,
            active_slot: superblock.active_slot,
            used_blocks: superblock.used_blocks,
            generation: superblock.generation,
        };
        let (used, records) = self.replay(&storage);
        storage.used_blocks = used;
        *self.storage.lock() = Some(storage);
        MountStatus::Mounted(records)
    }

    pub fn enable_persistence(&self) {
        self.recording.store(true, Ordering::Release);
    }

    fn replay(&self, storage: &Storage) -> (u64, usize) {
        let mut offset = 0u64;
        let mut records = 0usize;

        while offset < storage.used_blocks {
            let Some(first) = storage.read_block(storage.slot_start(storage.active_slot) + offset)
            else {
                break;
            };
            if first[..8] != RECORD_MAGIC {
                break;
            }
            let Some(kind) = get_u32(&first, 8) else {
                break;
            };
            let Some(length) = get_u32(&first, 12).map(|value| value as usize) else {
                break;
            };
            let Some(expected_crc) = get_u32(&first, 16) else {
                break;
            };
            if length == 0 || length > MAX_RECORD_PAYLOAD {
                break;
            }
            let total = RECORD_HEADER.saturating_add(length);
            let blocks = total.div_ceil(FS_BLOCK_SIZE);
            if offset
                .checked_add(blocks as u64)
                .is_none_or(|end| end > storage.used_blocks)
            {
                break;
            }

            let mut payload = Vec::with_capacity(length);
            let first_count = (FS_BLOCK_SIZE - RECORD_HEADER).min(length);
            payload.extend_from_slice(&first[RECORD_HEADER..RECORD_HEADER + first_count]);
            let mut complete = true;
            for block_index in 1..blocks {
                let Some(block) = storage.read_block(
                    storage.slot_start(storage.active_slot) + offset + block_index as u64,
                ) else {
                    complete = false;
                    break;
                };
                let remaining = length - payload.len();
                let count = remaining.min(FS_BLOCK_SIZE);
                payload.extend_from_slice(&block[..count]);
            }
            if !complete || payload.len() != length {
                break;
            }

            let mut state = crc32_update(0xffff_ffff, &first[..16]);
            state = crc32_update(state, &payload);
            if !state != expected_crc {
                break;
            }
            if !self.apply_record(kind, payload) {
                break;
            }
            offset += blocks as u64;
            records += 1;
        }

        (offset, records)
    }

    fn apply_record(&self, kind: u32, mut payload: Vec<u8>) -> bool {
        let Some(path_len) = get_u32(&payload, 0).map(|value| value as usize) else {
            return false;
        };
        if payload.len() < 4 + path_len {
            return false;
        }
        let Ok(path) = core::str::from_utf8(&payload[4..4 + path_len]) else {
            return false;
        };
        if !path.starts_with('/') || path.len() > MAX_PATH_LEN {
            return false;
        }
        if kind == RECORD_PUT {
            if payload.len() - (4 + path_len) > MAX_FILE_SIZE {
                return false;
            }
            let path = path.to_string();
            payload.drain(..4 + path_len);
            let _ = self.write_owned("/", &path, payload);
            return true;
        }
        let rest = &payload[4 + path_len..];

        match kind {
            RECORD_MKDIR => {
                let _ = self.mkdir("/", path);
            }
            RECORD_WRITE => {
                if rest.len() < 8 {
                    return false;
                }
                let Some(offset) = get_u64(rest, 0) else {
                    return false;
                };
                let data = &rest[8..];
                let Some(end) = offset.checked_add(data.len() as u64) else {
                    return false;
                };
                if end > MAX_FILE_SIZE as u64 {
                    return false;
                }
                if let Ok(node) = self.resolve("/", path) {
                    let mut guard = node.lock();
                    if guard.kind() == Kind::File {
                        guard.write_at(offset as usize, data);
                    }
                }
            }
            RECORD_TRUNCATE => {
                if let Ok(node) = self.resolve("/", path) {
                    let mut guard = node.lock();
                    if guard.kind() == Kind::File {
                        guard.truncate();
                    }
                }
            }
            RECORD_TRUNCATE_TO => {
                if rest.len() < 8 {
                    return false;
                }
                let Some(length) = get_u64(rest, 0) else {
                    return false;
                };
                if length > MAX_FILE_SIZE as u64 {
                    return false;
                }
                if let Ok(node) = self.resolve("/", path) {
                    let mut guard = node.lock();
                    if guard.kind() == Kind::File && guard.owned() {
                        guard.truncate_to(length as usize);
                    }
                }
            }
            RECORD_REMOVE => {
                let _ = self.remove("/", path);
            }
            _ => return false,
        }
        true
    }

    fn persist(&self, kind: u32, path: &str, data_offset: u64, data: &[u8]) -> Result<(), Error> {
        if !self.recording.load(Ordering::Acquire) {
            return Ok(());
        }
        if path.len() > MAX_PATH_LEN || !path.starts_with('/') {
            return Err(Error::Invalid);
        }
        match kind {
            RECORD_PUT => {
                if data.len() > MAX_FILE_SIZE {
                    return Err(Error::NoSpace);
                }
            }
            RECORD_WRITE => {
                let end = data_offset
                    .checked_add(data.len() as u64)
                    .ok_or(Error::NoSpace)?;
                if end > MAX_FILE_SIZE as u64 {
                    return Err(Error::NoSpace);
                }
            }
            RECORD_TRUNCATE_TO if data_offset > MAX_FILE_SIZE as u64 => {
                return Err(Error::NoSpace);
            }
            _ => {}
        }

        let mut guard = self.storage.lock();
        let Some(storage) = guard.as_mut() else {
            return Ok(());
        };
        let blocks = record_blocks_checked(kind, path.len(), data.len())?;

        if storage.used_blocks + blocks <= storage.slot_blocks {
            let active = storage.active_slot;
            let used = storage.used_blocks;
            write_record_at(storage, active, used, kind, path, data_offset, data)?;
            if !disk::flush() {
                return Err(Error::Io);
            }
            let generation = storage.generation + 1;
            commit_superblock(storage, active, used + blocks, generation)?;
            return Ok(());
        }

        let snapshot = self.snapshot_blocks()?;
        if snapshot + blocks > storage.slot_blocks {
            return Err(Error::NoSpace);
        }
        let target = 1 - storage.active_slot;
        let mut written = 0u64;
        self.emit_snapshot(storage, target, "/", &self.root.clone(), &mut written)?;
        if written != snapshot {
            return Err(Error::Io);
        }
        write_record_at(storage, target, written, kind, path, data_offset, data)?;
        if !disk::flush() {
            return Err(Error::Io);
        }
        let generation = storage.generation + 1;
        commit_superblock(storage, target, written + blocks, generation)?;
        Ok(())
    }

    fn snapshot_blocks(&self) -> Result<u64, Error> {
        let mut total = 0u64;
        self.count_snapshot("/", &self.root, &mut total)?;
        Ok(total)
    }

    fn count_snapshot(&self, path: &str, node: &NodeRef, total: &mut u64) -> Result<(), Error> {
        let entries: Vec<(String, NodeRef)> = {
            let guard = node.lock();
            if guard.kind() != Kind::Dir {
                return Ok(());
            }
            guard
                .children
                .iter()
                .map(|(name, child)| (name.clone(), child.clone()))
                .collect()
        };

        for (name, child) in entries {
            let child_path = join_path(path, &name);
            if child_path.len() > MAX_PATH_LEN {
                return Err(Error::Invalid);
            }
            let (kind, owned, size) = {
                let guard = child.lock();
                (guard.kind(), guard.owned(), guard.size())
            };
            match kind {
                Kind::Dir => {
                    add_record_blocks(total, RECORD_MKDIR, child_path.len(), 0)?;
                    self.count_snapshot(&child_path, &child, total)?;
                }
                Kind::File => {
                    if owned {
                        if size > MAX_FILE_SIZE {
                            return Err(Error::NoSpace);
                        }
                        add_record_blocks(total, RECORD_PUT, child_path.len(), size)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn emit_snapshot(
        &self,
        storage: &Storage,
        slot: u32,
        path: &str,
        node: &NodeRef,
        offset: &mut u64,
    ) -> Result<(), Error> {
        let entries: Vec<(String, NodeRef)> = {
            let guard = node.lock();
            if guard.kind() != Kind::Dir {
                return Ok(());
            }
            guard
                .children
                .iter()
                .map(|(name, child)| (name.clone(), child.clone()))
                .collect()
        };

        for (name, child) in entries {
            let child_path = join_path(path, &name);
            if child_path.len() > MAX_PATH_LEN {
                return Err(Error::Invalid);
            }
            let kind = {
                let guard = child.lock();
                match guard.kind() {
                    Kind::Dir => {
                        let blocks = record_blocks_checked(RECORD_MKDIR, child_path.len(), 0)?;
                        write_record_at(storage, slot, *offset, RECORD_MKDIR, &child_path, 0, &[])?;
                        *offset += blocks;
                        Kind::Dir
                    }
                    Kind::File => {
                        if let Some(data) = guard.owned_slice() {
                            if data.len() > MAX_FILE_SIZE {
                                return Err(Error::NoSpace);
                            }
                            let blocks =
                                record_blocks_checked(RECORD_PUT, child_path.len(), data.len())?;
                            write_record_at(
                                storage,
                                slot,
                                *offset,
                                RECORD_PUT,
                                &child_path,
                                0,
                                data,
                            )?;
                            *offset += blocks;
                        }
                        Kind::File
                    }
                }
            };
            if kind == Kind::Dir {
                self.emit_snapshot(storage, slot, &child_path, &child, offset)?;
            }
        }
        Ok(())
    }

    pub fn persist_write(&self, path: &str, offset: u64, data: &[u8]) -> Result<(), Error> {
        self.persist(RECORD_WRITE, path, offset, data)
    }

    pub fn persist_truncate(&self, path: &str) -> Result<(), Error> {
        self.persist(RECORD_TRUNCATE, path, 0, &[])
    }

    pub fn truncate(&self, cwd: &str, path: &str, length: usize) -> Result<(), Error> {
        let node = self.resolve(cwd, path)?;
        let normalized = self.normalize(cwd, path);
        self.truncate_node(&node, &normalized, length)
    }

    pub fn truncate_node(&self, node: &NodeRef, path: &str, length: usize) -> Result<(), Error> {
        if length > MAX_FILE_SIZE {
            return Err(Error::NoSpace);
        }
        {
            let guard = node.lock();
            if guard.kind() == Kind::Dir {
                return Err(Error::IsDir);
            }
            if !guard.owned() {
                return Err(Error::Invalid);
            }
        }
        self.persist(RECORD_TRUNCATE_TO, path, length as u64, &[])?;
        node.lock().truncate_to(length);
        Ok(())
    }

    pub fn resolve(&self, cwd: &str, path: &str) -> Result<NodeRef, Error> {
        let parts = components(cwd, path);
        self.walk(&parts)
    }

    pub fn normalize(&self, cwd: &str, path: &str) -> String {
        let parts = components(cwd, path);
        let mut out = String::from("/");
        for (index, part) in parts.iter().enumerate() {
            if index > 0 {
                out.push('/');
            }
            out.push_str(part);
        }
        out
    }

    pub fn mkdir(&self, cwd: &str, path: &str) -> Result<(), Error> {
        let normalized = self.normalize(cwd, path);
        let (parent, name) = self.parent(cwd, path)?;
        {
            let guard = parent.lock();
            if guard.kind != Kind::Dir {
                return Err(Error::NotDir);
            }
            if guard.children.contains_key(&name) {
                return Err(Error::Exists);
            }
        }
        self.persist(RECORD_MKDIR, &normalized, 0, &[])?;
        parent
            .lock()
            .children
            .insert(name, Arc::new(SpinLock::new(Node::directory())));
        Ok(())
    }

    pub fn create_file(&self, cwd: &str, path: &str) -> Result<(), Error> {
        let normalized = self.normalize(cwd, path);
        let (parent, name) = self.parent(cwd, path)?;
        {
            let guard = parent.lock();
            if guard.kind != Kind::Dir {
                return Err(Error::NotDir);
            }
            if guard.children.contains_key(&name) {
                return Err(Error::Exists);
            }
        }
        self.persist(RECORD_PUT, &normalized, 0, &[])?;
        parent
            .lock()
            .children
            .insert(name, Arc::new(SpinLock::new(Node::file(&[]))));
        Ok(())
    }

    pub fn add_static(&self, cwd: &str, path: &str, data: &'static [u8]) -> Result<(), Error> {
        let (parent, name) = self.parent(cwd, path)?;
        let mut guard = parent.lock();
        if guard.kind != Kind::Dir {
            return Err(Error::NotDir);
        }
        if guard.children.contains_key(&name) {
            return Err(Error::Exists);
        }
        guard
            .children
            .insert(name, Arc::new(SpinLock::new(Node::static_file(data))));
        Ok(())
    }

    pub fn write(&self, cwd: &str, path: &str, data: &[u8]) -> Result<(), Error> {
        let normalized = self.normalize(cwd, path);
        let (parent, name) = self.parent(cwd, path)?;
        let existing = {
            let guard = parent.lock();
            if guard.kind != Kind::Dir {
                return Err(Error::NotDir);
            }
            guard.children.get(&name).cloned()
        };

        if let Some(node) = &existing {
            let guard = node.lock();
            if guard.kind == Kind::Dir {
                return Err(Error::IsDir);
            }
            if !guard.owned() {
                return Err(Error::Invalid);
            }
        }

        self.persist(RECORD_PUT, &normalized, 0, data)?;

        match existing {
            Some(node) => {
                let mut guard = node.lock();
                let Some(target) = guard.data.owned_mut() else {
                    return Err(Error::Invalid);
                };
                target.clear();
                target.extend_from_slice(data);
                Ok(())
            }
            None => {
                let node = Arc::new(SpinLock::new(Node::file(data)));
                parent.lock().children.insert(name, node);
                Ok(())
            }
        }
    }

    fn write_owned(&self, cwd: &str, path: &str, data: Vec<u8>) -> Result<(), Error> {
        let (parent, name) = self.parent(cwd, path)?;
        let existing = {
            let guard = parent.lock();
            if guard.kind != Kind::Dir {
                return Err(Error::NotDir);
            }
            guard.children.get(&name).cloned()
        };

        match existing {
            Some(node) => {
                let mut guard = node.lock();
                if guard.kind == Kind::Dir {
                    return Err(Error::IsDir);
                }
                if !guard.owned() {
                    return Err(Error::Invalid);
                }
                guard.data = Data::Owned(data);
                Ok(())
            }
            None => {
                parent
                    .lock()
                    .children
                    .insert(name, Arc::new(SpinLock::new(Node::file_vec(data))));
                Ok(())
            }
        }
    }

    pub fn read(&self, cwd: &str, path: &str) -> Result<Vec<u8>, Error> {
        let node = self.resolve(cwd, path)?;
        let guard = node.lock();
        if guard.kind == Kind::Dir {
            return Err(Error::IsDir);
        }
        Ok(guard.data.as_slice().to_vec())
    }

    pub fn static_data(&self, cwd: &str, path: &str) -> Result<Option<&'static [u8]>, Error> {
        let node = self.resolve(cwd, path)?;
        let guard = node.lock();
        if guard.kind == Kind::Dir {
            return Err(Error::IsDir);
        }
        Ok(match guard.data {
            Data::Static(data) => Some(data),
            Data::Owned(_) => None,
        })
    }

    pub fn list(&self, cwd: &str, path: &str) -> Result<Vec<(String, Kind)>, Error> {
        let node = self.resolve(cwd, path)?;
        let children: Vec<(String, NodeRef)> = {
            let guard = node.lock();
            if guard.kind != Kind::Dir {
                return Err(Error::NotDir);
            }
            guard
                .children
                .iter()
                .map(|(name, child)| (name.clone(), child.clone()))
                .collect()
        };

        let mut out = Vec::new();
        for (name, child) in children {
            let kind = child.lock().kind;
            out.push((name, kind));
        }
        Ok(out)
    }

    pub fn remove_dir(&self, cwd: &str, path: &str) -> Result<(), Error> {
        let normalized = self.normalize(cwd, path);
        let (parent, name) = self.parent(cwd, path)?;
        let child = {
            let guard = parent.lock();
            if guard.kind != Kind::Dir {
                return Err(Error::NotDir);
            }
            guard.children.get(&name).cloned().ok_or(Error::NotFound)?
        };

        let non_empty = {
            let guard = child.lock();
            if guard.kind() != Kind::Dir {
                return Err(Error::NotDir);
            }
            !guard.children.is_empty()
        };
        if non_empty {
            return Err(Error::NotEmpty);
        }

        self.persist(RECORD_REMOVE, &normalized, 0, &[])?;
        parent.lock().children.remove(&name);
        Ok(())
    }

    pub fn remove(&self, cwd: &str, path: &str) -> Result<(), Error> {
        let normalized = self.normalize(cwd, path);
        let (parent, name) = self.parent(cwd, path)?;
        let child = {
            let guard = parent.lock();
            if guard.kind != Kind::Dir {
                return Err(Error::NotDir);
            }
            guard.children.get(&name).cloned().ok_or(Error::NotFound)?
        };

        let non_empty = {
            let guard = child.lock();
            guard.kind == Kind::Dir && !guard.children.is_empty()
        };
        if non_empty {
            return Err(Error::NotEmpty);
        }

        self.persist(RECORD_REMOVE, &normalized, 0, &[])?;
        parent.lock().children.remove(&name);
        Ok(())
    }

    fn parent(&self, cwd: &str, path: &str) -> Result<(NodeRef, String), Error> {
        let parts = components(cwd, path);
        let (name, parents) = parts.split_last().ok_or(Error::Invalid)?;
        let parent = self.walk(parents)?;
        Ok((parent, (*name).to_string()))
    }

    fn walk(&self, parts: &[&str]) -> Result<NodeRef, Error> {
        let mut current = self.root.clone();
        for name in parts {
            let next = {
                let guard = current.lock();
                if guard.kind != Kind::Dir {
                    return Err(Error::NotDir);
                }
                guard.children.get(*name).cloned()
            };
            current = next.ok_or(Error::NotFound)?;
        }
        Ok(current)
    }
}

fn components<'a>(cwd: &'a str, path: &'a str) -> Vec<&'a str> {
    let mut parts = Vec::new();
    if !path.starts_with('/') {
        for part in cwd.split('/') {
            add_component(&mut parts, part);
        }
    }
    for part in path.split('/') {
        add_component(&mut parts, part);
    }
    parts
}

fn add_component<'a>(parts: &mut Vec<&'a str>, part: &'a str) {
    match part {
        "" | "." => {}
        ".." => {
            parts.pop();
        }
        name => parts.push(name),
    }
}

fn join_path(parent: &str, name: &str) -> String {
    if parent == "/" {
        alloc::format!("/{}", name)
    } else {
        alloc::format!("{}/{}", parent, name)
    }
}

const fn make_crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut index = 0usize;
    while index < 256 {
        let mut value = index as u32;
        let mut bit = 0;
        while bit < 8 {
            if value & 1 != 0 {
                value = 0xedb8_8320 ^ (value >> 1);
            } else {
                value >>= 1;
            }
            bit += 1;
        }
        table[index] = value;
        index += 1;
    }
    table
}

const CRC_TABLE: [u32; 256] = make_crc_table();

fn crc32_update(mut crc: u32, bytes: &[u8]) -> u32 {
    for &byte in bytes {
        let index = ((crc ^ byte as u32) & 0xff) as usize;
        crc = CRC_TABLE[index] ^ (crc >> 8);
    }
    crc
}

fn crc32(bytes: &[u8]) -> u32 {
    !crc32_update(0xffff_ffff, bytes)
}

fn get_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes(slice.try_into().ok()?))
}

fn get_u64(bytes: &[u8], offset: usize) -> Option<u64> {
    let slice = bytes.get(offset..offset + 8)?;
    Some(u64::from_le_bytes(slice.try_into().ok()?))
}

fn put_u32(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_u64(bytes: &mut [u8], offset: usize, value: u64) {
    bytes[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

fn parse_superblock(bytes: &[u8; 512]) -> Option<StoredSuper> {
    if bytes[..8] != FS_MAGIC {
        return None;
    }
    if get_u32(bytes, 8)? != FS_VERSION || get_u32(bytes, 12)? != FS_BLOCK_SIZE as u32 {
        return None;
    }
    let total_blocks = get_u64(bytes, 16)?;
    let active_slot = get_u32(bytes, 24)?;
    let generation = get_u64(bytes, 32)?;
    let used_blocks = get_u64(bytes, 40)?;
    if crc32(&bytes[..508]) != get_u32(bytes, 508)? {
        return None;
    }
    if active_slot > 1 || total_blocks < 3 || generation == 0 {
        return None;
    }
    let slot_blocks = (total_blocks - 1) / 2;
    if slot_blocks == 0 || used_blocks > slot_blocks {
        return None;
    }
    Some(StoredSuper {
        total_blocks,
        active_slot,
        generation,
        used_blocks,
    })
}

fn build_superblock(
    total_blocks: u64,
    active_slot: u32,
    used_blocks: u64,
    generation: u64,
) -> [u8; 512] {
    let mut bytes = [0u8; 512];
    bytes[..8].copy_from_slice(&FS_MAGIC);
    put_u32(&mut bytes, 8, FS_VERSION);
    put_u32(&mut bytes, 12, FS_BLOCK_SIZE as u32);
    put_u64(&mut bytes, 16, total_blocks);
    put_u32(&mut bytes, 24, active_slot);
    put_u64(&mut bytes, 32, generation);
    put_u64(&mut bytes, 40, used_blocks);
    let crc = crc32(&bytes[..508]);
    put_u32(&mut bytes, 508, crc);
    bytes
}

fn commit_superblock(
    storage: &mut Storage,
    active_slot: u32,
    used_blocks: u64,
    generation: u64,
) -> Result<(), Error> {
    let bytes = build_superblock(storage.total_blocks, active_slot, used_blocks, generation);
    let copy = generation & 1;
    if !disk::write_sectors(storage.partition + copy, &bytes) {
        return Err(Error::Io);
    }
    let _ = disk::flush();
    storage.active_slot = active_slot;
    storage.used_blocks = used_blocks;
    storage.generation = generation;
    Ok(())
}

fn record_payload_len(kind: u32, path_len: usize, data_len: usize) -> Option<usize> {
    match kind {
        RECORD_MKDIR | RECORD_PUT | RECORD_TRUNCATE | RECORD_REMOVE | RECORD_WRITE
        | RECORD_TRUNCATE_TO => {}
        _ => return None,
    }
    let mut payload = 4usize.checked_add(path_len)?;
    if kind == RECORD_WRITE || kind == RECORD_TRUNCATE_TO {
        payload = payload.checked_add(8)?;
    }
    payload = payload.checked_add(data_len)?;
    Some(payload)
}

fn record_blocks_checked(kind: u32, path_len: usize, data_len: usize) -> Result<u64, Error> {
    let payload = record_payload_len(kind, path_len, data_len).ok_or(Error::NoSpace)?;
    if payload > MAX_RECORD_PAYLOAD || payload > u32::MAX as usize {
        return Err(Error::NoSpace);
    }
    let total = RECORD_HEADER.checked_add(payload).ok_or(Error::NoSpace)?;
    Ok(total.div_ceil(FS_BLOCK_SIZE) as u64)
}

fn add_record_blocks(
    total: &mut u64,
    kind: u32,
    path_len: usize,
    data_len: usize,
) -> Result<(), Error> {
    let blocks = record_blocks_checked(kind, path_len, data_len)?;
    *total = total.checked_add(blocks).ok_or(Error::NoSpace)?;
    Ok(())
}

fn write_record_at(
    storage: &Storage,
    slot: u32,
    offset_blocks: u64,
    kind: u32,
    path: &str,
    data_offset: u64,
    data: &[u8],
) -> Result<(), Error> {
    let payload_len = record_payload_len(kind, path.len(), data.len()).ok_or(Error::Invalid)?;
    if payload_len > MAX_RECORD_PAYLOAD || payload_len > u32::MAX as usize {
        return Err(Error::NoSpace);
    }
    let has_extra = kind == RECORD_WRITE || kind == RECORD_TRUNCATE_TO;
    let mut prefix =
        Vec::with_capacity(RECORD_HEADER + 4 + path.len() + if has_extra { 8 } else { 0 });
    prefix.resize(RECORD_HEADER, 0);
    prefix.extend_from_slice(&(path.len() as u32).to_le_bytes());
    prefix.extend_from_slice(path.as_bytes());
    if has_extra {
        prefix.extend_from_slice(&data_offset.to_le_bytes());
    }
    prefix[..8].copy_from_slice(&RECORD_MAGIC);
    put_u32(&mut prefix, 8, kind);
    put_u32(&mut prefix, 12, payload_len as u32);
    let mut state = crc32_update(0xffff_ffff, &prefix[..16]);
    state = crc32_update(state, &prefix[RECORD_HEADER..]);
    state = crc32_update(state, data);
    put_u32(&mut prefix, 16, !state);

    let total = prefix.len() + data.len();
    if total != RECORD_HEADER + payload_len {
        return Err(Error::Invalid);
    }
    let blocks = total.div_ceil(FS_BLOCK_SIZE) as u64;
    if offset_blocks
        .checked_add(blocks)
        .is_none_or(|end| end > storage.slot_blocks)
    {
        return Err(Error::NoSpace);
    }

    let mut prefix_offset = 0usize;
    let mut data_offset_cursor = 0usize;
    for block_index in 0..blocks {
        let mut block = [0u8; FS_BLOCK_SIZE];
        let mut filled = 0usize;
        if prefix_offset < prefix.len() {
            let count = (prefix.len() - prefix_offset).min(FS_BLOCK_SIZE);
            block[..count].copy_from_slice(&prefix[prefix_offset..prefix_offset + count]);
            prefix_offset += count;
            filled += count;
        }
        if filled < FS_BLOCK_SIZE && data_offset_cursor < data.len() {
            let count = (data.len() - data_offset_cursor).min(FS_BLOCK_SIZE - filled);
            block[filled..filled + count]
                .copy_from_slice(&data[data_offset_cursor..data_offset_cursor + count]);
            data_offset_cursor += count;
        }
        let fs_block = storage.slot_start(slot) + offset_blocks + block_index;
        if !storage.write_block(fs_block, &block) {
            return Err(Error::Io);
        }
    }
    Ok(())
}

fn find_partition() -> Option<(u64, u64)> {
    let mut header = [0u8; 512];
    if !disk::read_sectors(1, &mut header) {
        return None;
    }
    if header[..8] != *b"EFI PART" {
        return None;
    }
    let table_lba = get_u64(&header, 72)?;
    let entry_count = get_u32(&header, 80)? as usize;
    let entry_size = get_u32(&header, 84)? as usize;
    if entry_size < 48 || entry_count == 0 || entry_count > 1024 {
        return None;
    }

    for index in 0..entry_count {
        let byte_offset = index.checked_mul(entry_size)?;
        let first_sector = table_lba + (byte_offset / 512) as u64;
        let within = byte_offset % 512;
        let mut sector = [0u8; 512];
        if !disk::read_sectors(first_sector, &mut sector) {
            return None;
        }
        let mut entry = [0u8; 48];
        let take = (512 - within).min(48);
        entry[..take].copy_from_slice(&sector[within..within + take]);
        if take < 48 {
            let mut next = [0u8; 512];
            if !disk::read_sectors(first_sector + 1, &mut next) {
                return None;
            }
            entry[take..].copy_from_slice(&next[..48 - take]);
        }
        if entry[..16] != LINUX_FILESYSTEM_GUID {
            continue;
        }
        let first = get_u64(&entry, 32)?;
        let last = get_u64(&entry, 40)?;
        if last < first {
            return None;
        }
        return Some((first, last - first + 1));
    }
    None
}
