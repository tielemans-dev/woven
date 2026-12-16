use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use gpui::{BackgroundExecutor, RenderImage};

pub use woven_agents::kept::cards::{CardId, FOLDER};

const LINE_MOST: u64 = 4096;
const SIDE_MOST: u32 = 2048;

#[derive(Clone, Copy)]
enum File {
    Line,
    Picture,
    Log,
    Transcript,
}

impl File {
    fn name(self) -> &'static str {
        match self {
            File::Line => "line",
            File::Picture => "card.png",
            File::Log => "log",
            File::Transcript => "transcript.jsonl",
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct Pixels {
    pub bgra: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

impl std::fmt::Debug for Pixels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Pixels({}x{})", self.width, self.height)
    }
}

pub enum Picture {
    Leave,
    Remove,
    Write(Pixels),
    Taken(Arc<RenderImage>),
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Picture::Leave => f.write_str("Leave"),
            Picture::Remove => f.write_str("Remove"),
            Picture::Write(pixels) => write!(f, "Write({pixels:?})"),
            Picture::Taken(_) => f.write_str("Taken(…)"),
        }
    }
}

fn pixels(image: &RenderImage) -> Option<Pixels> {
    let size = image.size(0);
    Some(Pixels {
        bgra: image.as_bytes(0)?.to_vec(),
        width: u32::try_from(size.width.0).ok()?,
        height: u32::try_from(size.height.0).ok()?,
    })
}

#[derive(Debug, Default, PartialEq)]
pub struct Card {
    pub line: Option<String>,
    pub picture: Option<Pixels>,
}

#[derive(Clone)]
pub struct Plate {
    pub image: Arc<RenderImage>,
    pub size: (u32, u32),
}

impl PartialEq for Plate {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.image, &other.image)
    }
}

impl std::fmt::Debug for Plate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Plate({}x{})", self.size.0, self.size.1)
    }
}

impl Plate {
    fn of(pixels: Pixels) -> Option<Self> {
        let size = (pixels.width, pixels.height);
        let image = image::RgbaImage::from_raw(size.0, size.1, pixels.bgra)?;
        let image = Arc::new(RenderImage::new(vec![image::Frame::new(image)]));
        Some(Plate { image, size })
    }
}

#[derive(Clone, Default)]
pub struct Back {
    pub line: Option<String>,
    pub plate: Option<Plate>,
}

impl std::fmt::Debug for Back {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let line = self.line.as_ref().map(|_| "…");
        write!(f, "Back {{ line: {line:?}, plate: {:?} }}", self.plate)
    }
}

fn own_folder(root: &Path, id: &CardId) -> Option<PathBuf> {
    let id = CardId::parse(id.as_str())?;
    let folder = root.join(id.as_str());
    let real = std::fs::symlink_metadata(&folder).ok()?;
    (real.is_dir() && !root.symlink_metadata().ok()?.is_symlink()).then_some(folder)
}

fn private_folder(folder: &Path) -> Option<()> {
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    match builder.create(folder) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(_) => return None,
    }
    let real = std::fs::symlink_metadata(folder).ok()?;
    (real.is_dir() && !real.is_symlink()).then_some(())
}

fn write_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    crate::agents::clients::write_private(path, bytes)
}

fn png(pixels: &Pixels) -> Option<Vec<u8>> {
    use image::ImageEncoder;
    let mut rgba = pixels.bgra.clone();
    for pixel in rgba.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    let mut encoded = Vec::new();
    image::codecs::png::PngEncoder::new(&mut encoded)
        .write_image(
            &rgba,
            pixels.width,
            pixels.height,
            image::ExtendedColorType::Rgba8,
        )
        .ok()?;
    Some(encoded)
}

pub fn write(
    root: &Path,
    id: &CardId,
    line: Option<&str>,
    picture: &Picture,
    log: Option<&str>,
) -> bool {
    write_files(root, id, line, picture, Some(log))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Log {
    Write(String),
    Remove,
    Leave,
}

fn write_files(
    root: &Path,
    id: &CardId,
    line: Option<&str>,
    picture: &Picture,
    log: Option<Option<&str>>,
) -> bool {
    if line.is_none() && log == Some(None) && matches!(picture, Picture::Remove) {
        if let Some(folder) = own_folder(root, id) {
            for file in [File::Line, File::Picture, File::Log] {
                _ = std::fs::remove_file(folder.join(file.name()));
            }
            _ = std::fs::remove_dir(&folder);
        }
        return true;
    }
    let Some(id) = CardId::parse(id.as_str()) else {
        return false;
    };
    let folder = root.join(id.as_str());
    if private_folder(root)
        .and_then(|_| private_folder(&folder))
        .is_none()
    {
        return false;
    }
    let picture = match picture {
        Picture::Leave => None,
        Picture::Remove => Some(None),
        Picture::Write(pixels) => Some(png(pixels)),
        Picture::Taken(image) => Some(pixels(image).as_ref().and_then(png)),
    };
    let line = Some(line.map(|line| line.as_bytes().to_vec()));
    let log = log.map(|log| log.map(|log| log.as_bytes().to_vec()));
    let mut written = true;
    for (file, bytes) in [
        (File::Line, line),
        (File::Picture, picture),
        (File::Log, log),
    ] {
        let Some(bytes) = bytes else {
            continue;
        };
        let path = folder.join(file.name());
        written &= match bytes {
            Some(bytes) => write_new(&path, &bytes).is_ok(),
            None => {
                _ = std::fs::remove_file(&path);
                !path.exists()
            }
        };
    }
    written
}

pub fn read(root: &Path, id: &CardId) -> Card {
    let Some(folder) = own_folder(root, id) else {
        return Card::default();
    };
    Card {
        line: read_line(&folder.join(File::Line.name())),
        picture: read_picture(&folder.join(File::Picture.name())),
    }
}

pub fn read_log(root: &Path, id: &CardId) -> Option<Vec<super::log::Record>> {
    log_file(&own_folder(root, id)?.join(File::Log.name()))
}

fn log_file(path: &Path) -> Option<Vec<super::log::Record>> {
    use std::io::Read;
    if !std::fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let most = super::log::MOST as u64;
    let mut bytes = Vec::new();
    (std::fs::File::open(path).ok()?.take(most + 1))
        .read_to_end(&mut bytes)
        .ok()?;
    super::log::read(&String::from_utf8(bytes).ok()?)
}

pub fn write_transcript(root: &Path, id: &CardId, items: &[crate::agents::model::Item]) -> bool {
    let Some(id) = CardId::parse(id.as_str()) else {
        return false;
    };
    let folder = root.join(id.as_str());
    if private_folder(root)
        .and_then(|_| private_folder(&folder))
        .is_none()
    {
        return false;
    }
    let file = super::transcript::write(items);
    write_new(&folder.join(File::Transcript.name()), file.as_bytes()).is_ok()
}

pub fn read_transcript(root: &Path, id: &CardId) -> Option<Vec<crate::agents::model::Item>> {
    use std::io::Read;
    let path = own_folder(root, id)?.join(File::Transcript.name());
    if !std::fs::symlink_metadata(&path).ok()?.is_file() {
        return None;
    }
    let most = super::transcript::MOST;
    let mut bytes = Vec::new();
    (std::fs::File::open(&path).ok()?.take(most + 1))
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > most {
        return None;
    }
    super::transcript::read(&String::from_utf8(bytes).ok()?)
}

fn read_line(path: &Path) -> Option<String> {
    use std::io::Read;
    if !std::fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    (std::fs::File::open(path).ok()?.take(LINE_MOST + 1))
        .read_to_end(&mut bytes)
        .ok()?;
    let line = String::from_utf8(bytes).ok()?;
    let shaped = line.len() as u64 <= LINE_MOST && !line.chars().any(char::is_control);
    shaped.then_some(line)
}

fn read_picture(path: &Path) -> Option<Pixels> {
    if !std::fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes));
    reader.set_format(image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(SIDE_MOST);
    limits.max_image_height = Some(SIDE_MOST);
    reader.limits(limits);
    let rgba = reader.decode().ok()?.into_rgba8();
    let (width, height) = rgba.dimensions();
    let mut bgra = rgba.into_raw();
    for pixel in bgra.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Some(Pixels {
        bgra,
        width,
        height,
    })
}

pub fn remove(root: &Path, id: &CardId) -> bool {
    match own_folder(root, id) {
        Some(folder) => std::fs::remove_dir_all(&folder).is_ok() || !folder.exists(),
        None => !root.join(id.as_str()).exists(),
    }
}

pub fn remove_all(root: &Path) {
    if std::fs::symlink_metadata(root).is_ok_and(|real| real.is_dir()) {
        _ = std::fs::remove_dir_all(root);
    }
}

pub fn sweep(root: &Path, kept: &[CardId]) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(id) = name.to_str().and_then(CardId::parse) else {
            continue;
        };
        if !kept.contains(&id) {
            remove(root, &id);
        }
    }
    _ = std::fs::remove_dir(root);
}

fn stopped_messages(records: Vec<super::log::Record>) -> Vec<crate::agents::model::Item> {
    use super::log::Record;
    use crate::agents::model::{Item, Part};
    records
        .into_iter()
        .filter_map(|record| match record {
            Record::You(text) => Some(Item::User(vec![Part::Text(text)])),
            Record::Said(text) | Record::Answer { text, .. } => Some(Item::Said(text)),
            _ => None,
        })
        .collect()
}

#[derive(Debug)]
pub enum Job {
    Write {
        root: PathBuf,
        id: CardId,
        line: Option<String>,
        picture: Picture,
        log: Log,
    },
    Remove(PathBuf, Vec<CardId>),
    RemoveAll(PathBuf),
    Sweep(PathBuf, Vec<CardId>),
    Read(
        PathBuf,
        Vec<CardId>,
        futures::channel::oneshot::Sender<Vec<(CardId, Back)>>,
    ),
    Transcript(PathBuf, CardId, Vec<crate::agents::model::Item>),
    ReadStopped(
        PathBuf,
        CardId,
        futures::channel::oneshot::Sender<Option<Vec<crate::agents::model::Item>>>,
    ),
    ReadTranscript(
        PathBuf,
        CardId,
        futures::channel::oneshot::Sender<Option<Vec<crate::agents::model::Item>>>,
    ),
    ReadLog(
        PathBuf,
        CardId,
        futures::channel::oneshot::Sender<Option<Vec<super::log::Record>>>,
    ),
}

impl Job {
    fn run(self) {
        match self {
            Job::Write {
                root,
                id,
                line,
                picture,
                log,
            } => {
                let log = match &log {
                    Log::Write(log) => Some(Some(log.as_str())),
                    Log::Remove => Some(None),
                    Log::Leave => None,
                };
                _ = write_files(&root, &id, line.as_deref(), &picture, log)
            }
            Job::Remove(root, ids) => {
                for id in &ids {
                    remove(&root, id);
                }
            }
            Job::RemoveAll(root) => remove_all(&root),
            Job::Sweep(root, kept) => sweep(&root, &kept),
            Job::Read(root, ids, answer) => {
                let back = (ids.into_iter())
                    .map(|id| {
                        let card = read(&root, &id);
                        let plate = card.picture.and_then(Plate::of);
                        (
                            id,
                            Back {
                                line: card.line,
                                plate,
                            },
                        )
                    })
                    .collect();
                _ = answer.send(back);
            }
            Job::ReadLog(root, id, answer) => _ = answer.send(read_log(&root, &id)),
            Job::Transcript(root, id, items) => _ = write_transcript(&root, &id, &items),
            Job::ReadStopped(root, id, answer) => {
                _ = answer.send(read_log(&root, &id).map(stopped_messages));
            }
            Job::ReadTranscript(root, id, answer) => _ = answer.send(read_transcript(&root, &id)),
        }
    }
}

#[derive(Clone, Default)]
pub struct Queue {
    waiting: Arc<Mutex<Waiting>>,
    writer: Arc<Mutex<()>>,
}

#[derive(Default)]
struct Waiting {
    jobs: VecDeque<Job>,
    running: bool,
}

impl Queue {
    pub fn ask(&self, job: Job, executor: &BackgroundExecutor) {
        {
            let mut waiting = self
                .waiting
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            waiting.jobs.push_back(job);
            if std::mem::replace(&mut waiting.running, true) {
                return;
            }
        }
        let queue = self.clone();
        executor.spawn(async move { queue.finish() }).detach();
    }

    pub fn finish(&self) {
        let _writer = self
            .writer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        loop {
            let job = {
                let mut waiting = self
                    .waiting
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                match waiting.jobs.pop_front() {
                    Some(job) => job,
                    None => {
                        waiting.running = false;
                        return;
                    }
                }
            };
            job.run();
        }
    }
}

#[cfg(test)]
mod tests;
