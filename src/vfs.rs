use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ptr::null_mut;
use core::sync::atomic::{AtomicPtr, Ordering};

use crate::sync::SpinLock;

pub type NodeRef = Arc<SpinLock<Node>>;

static ROOT: AtomicPtr<FileSystem> = AtomicPtr::new(null_mut());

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
        Self {
            kind: Kind::File,
            data: Data::Owned(data.to_vec()),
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

    pub fn truncate(&mut self) {
        if let Some(data) = self.data.owned_mut() {
            data.clear();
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
        if offset > target.len() {
            target.resize(offset, 0);
        }
        let end = offset + data.len();
        if end > target.len() {
            target.resize(end, 0);
        }
        target[offset..end].copy_from_slice(data);
        data.len()
    }
}

#[derive(Clone, Copy)]
pub enum Error {
    NotFound,
    NotDir,
    IsDir,
    Exists,
    NotEmpty,
    Invalid,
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
        }
    }
}

pub struct FileSystem {
    root: NodeRef,
}

impl FileSystem {
    pub fn new() -> Self {
        let fs = Self {
            root: Arc::new(SpinLock::new(Node::directory())),
        };

        let _ = fs.mkdir("/", "bin");
        let _ = fs.mkdir("/", "dev");
        let _ = fs.mkdir("/", "etc");
        let _ = fs.mkdir("/", "home");
        let _ = fs.mkdir("/", "tmp");
        let _ = fs.write(
            "/",
            "readme",
            b"welcome to zuse\nthis filesystem lives in kernel memory\n",
        );

        fs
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
            .insert(name, Arc::new(SpinLock::new(Node::directory())));
        Ok(())
    }

    pub fn create_file(&self, cwd: &str, path: &str) -> Result<(), Error> {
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

    pub fn remove(&self, cwd: &str, path: &str) -> Result<(), Error> {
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
