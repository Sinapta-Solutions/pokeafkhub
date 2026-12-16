use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs::{self, DirBuilder, File};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) const MESSAGE: &str = "pokeafk.hub.dev.windows";
const DAY_MS: u64 = 24 * 60 * 60 * 1000;
const GAP_MS: u64 = 75_000;
const MAX_BYTES: u64 = 24 * 1024 * 1024;
const MAX_EVENTS: usize = 24;
const MAX_PAYLOAD: usize = 24 * 1024;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum End {
    Stopped,
    Expired,
    Limit,
}

#[derive(Deserialize, Serialize)]
struct Run {
    start_ms: u64,
    deadline_ms: u64,
    last_ms: Option<u64>,
    document: Option<String>,
    document_number: u32,
    next_sequence: u32,
    #[serde(default)]
    photos: bool,
    end: Option<End>,
}

impl Run {
    fn active(&self) -> bool {
        self.end.is_none()
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Invasion,
    Social,
    Shiny,
    Tournament,
    Coliseum,
    Toast,
    Settings,
    Pc,
    Mart,
    PurchaseConfirm,
    SaleConfirm,
    Receipt,
    Battle,
    Evolution,
    Route,
    Survival,
    Reconnect,
    AlertDialog,
    Modal,
    Notice,
    Floating,
    GamePanel,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    Close,
    Cancel,
    Confirm,
    View,
    Claim,
    Other,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Target {
    Mart,
    HuntReturn,
    Pc,
    Buy,
    Sell,
    ConfirmPurchase,
    ConfirmSale,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Control {
    action: Action,
    rect: [i32; 4],
    enabled: bool,
    exposed: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Cover {
    target: Target,
    points: u8,
    tested: u8,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Open,
    Change,
    Close,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
enum Event {
    DocumentStart {
        observed_ms: u64,
        viewport: [u16; 2],
        visible: bool,
    },
    Heartbeat {
        observed_ms: u64,
        viewport: [u16; 2],
        visible: bool,
        dropped: u32,
    },
    Overlay {
        observed_ms: u64,
        phase: Phase,
        key: u32,
        kind: Kind,
        rect: [i32; 4],
        depth: u8,
        position: [u16; 8],
        layer: i16,
        modal: bool,
        controls: Vec<Control>,
        covers: Vec<Cover>,
    },
}

fn rect_valid(rect: [i32; 4]) -> bool {
    rect.iter().all(|value| (-65_535..=65_535).contains(value)) && rect[2] >= 0 && rect[3] >= 0
}

impl Event {
    fn valid(&self, start: u64, now: u64) -> bool {
        let observed = match self {
            Self::DocumentStart { observed_ms, .. }
            | Self::Heartbeat { observed_ms, .. }
            | Self::Overlay { observed_ms, .. } => *observed_ms,
        };
        if observed < start || observed > now.saturating_add(2000) {
            return false;
        }
        match self {
            Self::Overlay {
                rect,
                controls,
                covers,
                ..
            } => {
                rect_valid(*rect)
                    && controls.len() <= 10
                    && covers.len() <= 7
                    && controls.iter().all(|control| rect_valid(control.rect))
                    && covers.iter().all(|entry| {
                        entry.points >= 1 && entry.points <= entry.tested && entry.tested <= 9
                    })
            }
            _ => true,
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Status,
    Batch {
        run: u64,
        document: String,
        sequence: u32,
        events: Vec<Event>,
        #[serde(default)]
        frame: Option<PhotoFrame>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PhotoFrame {
    at_ms: u64,
    viewport: [u16; 2],
    masks: Vec<[u16; 4]>,
    keys: Vec<u32>,
    token: String,
}

impl PhotoFrame {
    fn valid(&self, now: u64) -> bool {
        let [width, height] = self.viewport;
        width > 0
            && height > 0
            && width <= 8192
            && height <= 8192
            && self.at_ms <= now
            && now - self.at_ms <= 1500
            && !self.token.is_empty()
            && self.token.len() <= 128
            && self.keys.len() <= MAX_EVENTS
            && self.masks.len() <= 16
            && self.masks.iter().all(|&[x, y, w, h]| {
                w > 0
                    && h > 0
                    && u32::from(x) + u32::from(w) <= u32::from(width)
                    && u32::from(y) + u32::from(h) <= u32::from(height)
            })
    }
}

pub(crate) struct PhotoTicket {
    run: u64,
    document: u32,
    sequence: u32,
    frame: PhotoFrame,
    keys: Vec<u32>,
}

fn uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(i, byte)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
}

struct Store {
    root: PathBuf,
    _lock: File,
}

impl Store {
    fn open(dir: &Path, account: u8, create: bool) -> io::Result<Option<Self>> {
        if !(1..=4).contains(&account) {
            return Err(io::Error::other("Conta inválida."));
        }
        let root = dir.join("captura-janelas").join(format!("conta-{account}"));
        if !create && !root.is_dir() {
            return Ok(None);
        }
        if create {
            DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&root)?;
        }
        let lock = File::options()
            .write(true)
            .create(true)
            .mode(0o600)
            .open(root.join("lock"))?;
        lock.lock()?;
        Ok(Some(Self { root, _lock: lock }))
    }

    fn run(&self) -> io::Result<Option<Run>> {
        match fs::read(self.root.join("estado.json")) {
            Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn save(&self, run: &Run) -> io::Result<()> {
        let path = self.root.join(".estado-novo");
        {
            let file = File::options()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&path)?;
            serde_json::to_writer(&file, run)?;
        }
        fs::rename(path, self.root.join("estado.json"))
    }

    fn journal(&self, run: &Run) -> PathBuf {
        self.root.join(format!("janelas-{}.jsonl", run.start_ms))
    }

    fn append(&self, run: &Run, row: &Value, final_record: bool) -> io::Result<bool> {
        let mut bytes = serde_json::to_vec(row)?;
        bytes.push(b'\n');
        let mut file = File::options()
            .append(true)
            .create(true)
            .mode(0o600)
            .open(self.journal(run))?;
        if !final_record && file.metadata()?.len().saturating_add(bytes.len() as u64) > MAX_BYTES {
            return Ok(false);
        }
        file.write_all(&bytes)?;
        Ok(true)
    }

    fn finish(&self, run: &mut Run, end: End, now: u64) -> io::Result<()> {
        self.append(run, &json!({
            "event": "end", "reason": end, "at_ms": now, "deadline_ms": run.deadline_ms,
            "last_evidence_ms": run.last_ms,
            "evidence_near_deadline": matches!(end, End::Expired)
                && run.last_ms.is_some_and(|last| run.deadline_ms.saturating_sub(last) <= GAP_MS),
        }), true)?;
        run.end = Some(end);
        self.save(run)
    }

    fn expire(&self, run: &mut Run, now: u64) -> io::Result<()> {
        if run.active() && now >= run.deadline_ms {
            self.finish(run, End::Expired, now)?;
        }
        Ok(())
    }

    fn batch(
        &self,
        run: &mut Run,
        doc: String,
        sequence: u32,
        events: Vec<Event>,
        frame: Option<PhotoFrame>,
        now: u64,
        enqueue: &mut impl FnMut(PhotoTicket) -> bool,
    ) -> io::Result<bool> {
        if events.is_empty()
            || events.len() > MAX_EVENTS
            || doc.len() != 32
            || !doc.bytes().all(|byte| byte.is_ascii_hexdigit())
            || !events.iter().all(|event| event.valid(run.start_ms, now))
        {
            return Ok(false);
        }
        let new_document = run.document.as_ref() != Some(&doc);
        let expected = if new_document { 0 } else { run.next_sequence };
        if sequence != expected && new_document {
            return Ok(false);
        }
        // An acknowledged batch may reach the page after its timeout. Avoid replaying it.
        if sequence < expected {
            return Ok(true);
        }
        let has_start = matches!(events.first(), Some(Event::DocumentStart { .. }));
        if new_document != has_start
            || events
                .iter()
                .skip(1)
                .any(|event| matches!(event, Event::DocumentStart { .. }))
        {
            return Ok(false);
        }
        let number = run.document_number.saturating_add(u32::from(new_document));
        let previous_ms = run.last_ms.unwrap_or(run.start_ms);
        let gap = (now.saturating_sub(previous_ms) > GAP_MS || sequence > expected || new_document)
            .then(|| {
                json!({
                    "last_ms": previous_ms, "next_ms": now,
                    "reason": if run.last_ms.is_none() { "first_document" }
                        else if new_document { "document_changed" }
                        else if sequence > expected { "batch_missing" }
                        else { "heartbeat_gap" },
                    "missing_batches": sequence.saturating_sub(expected),
                })
            });
        let open_keys: Vec<u32> = events
            .iter()
            .filter_map(|event| match event {
                Event::Overlay {
                    phase: Phase::Open,
                    key,
                    ..
                } => Some(*key),
                _ => None,
            })
            .collect();
        let (mut photo_state, mut photo_keys, mut absent_keys) =
            (None, Vec::new(), open_keys.clone());
        if run.photos && !open_keys.is_empty() {
            photo_state = Some("frame_unavailable");
            if let Some(frame) = frame.filter(|frame| frame.valid(now)) {
                photo_keys = open_keys
                    .iter()
                    .copied()
                    .filter(|key| frame.keys.contains(key))
                    .collect();
                absent_keys.retain(|key| !photo_keys.contains(key));
                photo_state = Some(if photo_keys.is_empty() {
                    "no_longer_visible"
                } else if enqueue(PhotoTicket {
                    run: run.start_ms,
                    document: number,
                    sequence,
                    frame,
                    keys: photo_keys.clone(),
                }) {
                    "queued"
                } else {
                    "queue_full"
                });
            }
        }
        let row = json!({
            "event": "batch", "at_ms": now, "document": number,
            "sequence": sequence, "coverage_gap": gap, "events": events,
            "photo": photo_state.map(|state| json!({"state":state,"keys":photo_keys,"unavailable_keys":absent_keys})),
        });
        if !self.append(run, &row, false)? {
            self.finish(run, End::Limit, now)?;
            return Ok(false);
        }
        run.last_ms = Some(now);
        run.document = Some(doc);
        run.document_number = number;
        run.next_sequence = sequence.saturating_add(1);
        self.save(run)?;
        Ok(true)
    }
}

#[derive(Serialize)]
pub(crate) struct Status {
    pub(crate) active: bool,
    pub(crate) start_ms: u64,
    pub(crate) deadline_ms: u64,
    pub(crate) last_ms: Option<u64>,
    pub(crate) file: PathBuf,
    pub(crate) photos: bool,
}

fn snapshot(store: &Store, run: &Run) -> Status {
    Status {
        active: run.active(),
        start_ms: run.start_ms,
        deadline_ms: run.deadline_ms,
        last_ms: run.last_ms,
        file: store.journal(run),
        photos: run.photos,
    }
}

pub(crate) fn control(dir: &Path, account: u8, action: &str) -> io::Result<Option<Status>> {
    let Some(store) = Store::open(dir, account, action == "start")? else {
        return Ok(None);
    };
    let now = now_ms();
    let mut run = store.run()?;
    if let Some(run) = run.as_mut() {
        store.expire(run, now)?;
    }
    match action {
        "start" if !run.as_ref().is_some_and(Run::active) => {
            let new = Run {
                start_ms: now,
                deadline_ms: now + DAY_MS,
                last_ms: None,
                document: None,
                document_number: 0,
                next_sequence: 0,
                photos: true,
                end: None,
            };
            store.append(
                &new,
                &json!({"event":"start","at_ms":now,"deadline_ms":new.deadline_ms,"schema":1}),
                true,
            )?;
            store.save(&new)?;
            run = Some(new);
        }
        "stop" => {
            if let Some(run) = run.as_mut().filter(|run| run.active()) {
                store.finish(run, End::Stopped, now)?;
            }
        }
        "photos" => {
            if let Some(run) = run.as_mut().filter(|run| run.active() && !run.photos) {
                run.photos = true;
                store.append(run, &json!({"event":"photos_enabled","at_ms":now}), false)?;
                store.save(run)?;
            }
        }
        "status" | "start" => (),
        _ => return Err(io::Error::other("Ação de captura inválida.")),
    }
    Ok(run.as_ref().map(|run| snapshot(&store, run)))
}

fn accept_with_photos(
    dir: &Path,
    account: u8,
    request: &Value,
    now: u64,
    mut enqueue: impl FnMut(PhotoTicket) -> bool,
) -> io::Result<Value> {
    if request.to_string().len() > MAX_PAYLOAD {
        return Ok(json!({"accepted":false}));
    }
    let Ok(request) = serde_json::from_value::<Request>(request.clone()) else {
        return Ok(json!({"accepted":false}));
    };
    let Some(store) = Store::open(dir, account, false)? else {
        return Ok(Value::Null);
    };
    let Some(mut run) = store.run()? else {
        return Ok(Value::Null);
    };
    store.expire(&mut run, now)?;
    match request {
        Request::Status => Ok(if run.active() {
            json!({"run":run.start_ms,"deadline_ms":run.deadline_ms,"photos":run.photos})
        } else {
            Value::Null
        }),
        Request::Batch {
            run: id,
            document,
            sequence,
            events,
            frame,
        } => {
            let accepted = run.active()
                && id == run.start_ms
                && store.batch(
                    &mut run,
                    document,
                    sequence,
                    events,
                    frame,
                    now,
                    &mut enqueue,
                )?;
            Ok(json!({"accepted":accepted, "active":run.active() && id == run.start_ms}))
        }
    }
}

#[cfg(test)]
fn accept(dir: &Path, account: u8, request: &Value, now: u64) -> io::Result<Value> {
    accept_with_photos(dir, account, request, now, |_| false)
}

pub(crate) fn reply(
    dir: &Path,
    account: u8,
    frame: &Value,
    enqueue: impl FnMut(PhotoTicket) -> bool,
) -> Option<Value> {
    let id = frame["id"].as_str().filter(|value| uuid(value))?;
    Some(json!({
        "type": MESSAGE, "id": id,
        "result": accept_with_photos(dir, account, &frame["request"], now_ms(), enqueue)
            .unwrap_or_else(|_| json!({"unavailable":true})),
    }))
}

#[cfg(feature = "toolbar")]
fn mask_png(png: Vec<u8>, frame: &PhotoFrame) -> Result<Vec<u8>, &'static str> {
    use gtk4::gdk_pixbuf::{Colorspace, Pixbuf};
    let picture = Pixbuf::from_read(std::io::Cursor::new(png)).map_err(|_| "invalid_png")?;
    let [css_width, css_height] = frame.viewport.map(usize::from);
    let (width, height) = (picture.width() as usize, picture.height() as usize);
    // Chromium's CSS pixels and the compositor's logical pixels can differ with zoom or DPI.
    // Accept one uniform scale, allowing only the rounding of a pixel per edge.
    if width > 8192
        || height > 8192
        || css_width == 0
        || css_height == 0
        || width * 2 < css_width
        || height * 2 < css_height
        || width > css_width * 2
        || height > css_height * 2
        || (width * css_height).abs_diff(height * css_width) > css_width + css_height
    {
        return Err("viewport_mismatch");
    }
    let mut bytes = picture.read_pixel_bytes().as_ref().to_vec();
    let stride = picture.rowstride() as usize;
    let channels = picture.n_channels() as usize;
    for &[x, y, w, h] in &frame.masks {
        let [x, y, w, h] = [x, y, w, h].map(usize::from);
        let left = (x * width / css_width).saturating_sub(1);
        let top = (y * height / css_height).saturating_sub(1);
        let right = (((x + w) * width).div_ceil(css_width) + 1).min(width);
        let bottom = (((y + h) * height).div_ceil(css_height) + 1).min(height);
        for dy in top..bottom {
            let start = dy * stride + left * channels;
            let end = dy * stride + right * channels;
            for pixel in bytes[start..end].chunks_exact_mut(channels) {
                pixel[..3].copy_from_slice(&[31, 34, 40]);
                if channels == 4 {
                    pixel[3] = 255;
                }
            }
        }
    }
    Pixbuf::from_mut_slice(
        bytes,
        Colorspace::Rgb,
        channels == 4,
        8,
        picture.width(),
        picture.height(),
        picture.rowstride(),
    )
    .save_to_bufferv("png", &[])
    .map_err(|_| "encode_failed")
}

#[cfg(feature = "toolbar")]
fn save_photo(
    dir: &Path,
    account: u8,
    ticket: PhotoTicket,
    capture: impl FnOnce(&str) -> Result<Vec<u8>, &'static str>,
) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let picked = now_ms();
    let Some(store) = Store::open(dir, account, false)? else {
        return Ok(());
    };
    let Some(run) = store.run()? else {
        return Ok(());
    };
    if run.start_ms != ticket.run || !run.active() || !run.photos || picked >= run.deadline_ms {
        return Ok(());
    }
    let expires = run.deadline_ms;
    drop(store);
    let pixels = if !ticket.frame.valid(picked) {
        Err("frame_stale")
    } else {
        capture(&ticket.frame.token).and_then(|png| mask_png(png, &ticket.frame))
    };
    let taken_ms = now_ms();
    let Some(store) = Store::open(dir, account, false)? else {
        return Ok(());
    };
    let Some(run) = store.run()? else {
        return Ok(());
    };
    if run.start_ms != ticket.run || !run.active() || !run.photos || taken_ms >= expires {
        return Ok(());
    }
    let write_picture = |png: &[u8]| -> Result<PathBuf, &'static str> {
        const MAX_IMAGES: usize = 512;
        const MAX_PHOTO_BYTES: u64 = 256 * 1024 * 1024;
        let folder = format!("imagens-{}", ticket.run);
        let photos = store.root.join(&folder);
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&photos)
            .map_err(|_| "directory_unavailable")?;
        let meta = fs::symlink_metadata(&photos).map_err(|_| "directory_unavailable")?;
        if !meta.is_dir() || meta.permissions().mode() & 0o777 != 0o700 {
            return Err("directory_unavailable");
        }
        let (mut count, mut bytes) = (0, 0_u64);
        for entry in fs::read_dir(&photos).map_err(|_| "directory_unavailable")? {
            let entry = entry.map_err(|_| "directory_unavailable")?;
            count += 1;
            bytes =
                bytes.saturating_add(entry.metadata().map_err(|_| "directory_unavailable")?.len());
            if count >= MAX_IMAGES || bytes.saturating_add(png.len() as u64) > MAX_PHOTO_BYTES {
                return Err("photo_limit");
            }
        }
        if png.len() as u64 > MAX_PHOTO_BYTES {
            return Err("photo_limit");
        }
        let filename = format!("{}-{}.png", ticket.document, ticket.sequence);
        let path = photos.join(&filename);
        let mut file = File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .map_err(|_| "write_failed")?;
        if file.write_all(png).is_err() {
            let _ = fs::remove_file(path);
            return Err("write_failed");
        }
        Ok(PathBuf::from(folder).join(filename))
    };
    let result = if !ticket.frame.valid(taken_ms) {
        Err("frame_stale")
    } else {
        pixels.and_then(|png| write_picture(&png))
    };
    let record = json!({
        "event":"photo", "at_ms":taken_ms, "sampled_ms":ticket.frame.at_ms,
        "document":ticket.document, "sequence":ticket.sequence, "keys":ticket.keys,
        "file":result.as_ref().ok(), "reason":result.as_ref().err(),
    });
    if !store.append(&run, &record, false)? {
        if let Ok(path) = result {
            let _ = fs::remove_file(store.root.join(path));
        }
    }
    Ok(())
}

#[cfg(feature = "toolbar")]
pub(crate) fn photo_worker(
    dir: &Path,
    account: u8,
    capture: impl Fn(u64, &str) -> Result<Vec<u8>, &'static str> + Send + 'static,
) -> std::sync::mpsc::SyncSender<(PhotoTicket, u64)> {
    let dir = dir.to_path_buf();
    let (send, receive) = std::sync::mpsc::sync_channel(2);
    std::thread::spawn(move || {
        while let Ok((ticket, revision)) = receive.recv() {
            let _ = save_photo(&dir, account, ticket, |token| capture(revision, token));
        }
    });
    send
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "toolbar")]
    #[test]
    fn photos_are_private_masked_linked_and_never_repeat_on_replay() {
        use gtk4::gdk_pixbuf::{Colorspace, Pixbuf};
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!(
            "hub-photo-test-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let run = control(&dir, 1, "start").unwrap().unwrap();
        assert!(run.photos);
        let at = now_ms();
        let doc = "98ac6bb755b9484683a617c097e1a2fa";
        let overlay = |key| {
            json!({"event":"overlay","observed_ms":at,"phase":"open",
            "key":key,"kind":"invasion","rect":[1,1,2,2],"depth":1,"position":[1,0,0,0,0,0,0,0],
            "layer":3,"modal":false,"controls":[],"covers":[]})
        };
        let request = json!({
            "op":"batch","run":run.start_ms,"document":doc,"sequence":0,
            "events":[{"event":"document_start","observed_ms":at,"viewport":[4,4],"visible":true},
                overlay(1),overlay(2)],
            "frame":{"at_ms":at,"viewport":[4,4],"masks":[[2,2,1,1]],"keys":[1],"token":"private-test-doc"}
        });
        let mut ticket = None;
        assert_eq!(
            accept_with_photos(&dir, 1, &request, at, |item| {
                ticket = Some(item);
                true
            })
            .unwrap()["accepted"],
            true
        );
        assert_eq!(
            accept_with_photos(&dir, 1, &request, at, |_| panic!("replayed photo")).unwrap()["accepted"],
            true
        );
        let raw = Pixbuf::from_mut_slice(vec![255u8; 48], Colorspace::Rgb, false, 8, 4, 4, 12)
            .save_to_bufferv("png", &[])
            .unwrap();
        save_photo(&dir, 1, ticket.unwrap(), |token| {
            assert_eq!(token, "private-test-doc");
            Ok(raw)
        })
        .unwrap();
        let contents = fs::read_to_string(&run.file).unwrap();
        assert!(!contents.contains("private-test-doc"));
        let records: Vec<Value> = contents
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(records[1]["photo"]["unavailable_keys"], json!([2]));
        assert_eq!(records[2]["keys"], json!([1]));
        let path = run
            .file
            .parent()
            .unwrap()
            .join(records[2]["file"].as_str().unwrap());
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let picture = Pixbuf::from_file(path).unwrap();
        let bytes = picture.read_pixel_bytes();
        assert_eq!(&bytes.as_ref()[..3], &[255, 255, 255]);
        let begin = picture.rowstride() as usize + 3;
        assert_eq!(&bytes.as_ref()[begin..begin + 3], &[31, 34, 40]);
        assert_eq!(
            control(&dir, 1, "status").unwrap().unwrap().deadline_ms,
            run.deadline_ms
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn photos_map_fractional_wayland_scale_and_reject_mixed_layout() {
        use gtk4::gdk_pixbuf::{Colorspace, Pixbuf};
        const W: i32 = 1176;
        const H: i32 = 596;
        let raw = Pixbuf::from_mut_slice(
            vec![255u8; (W * H * 3) as usize],
            Colorspace::Rgb,
            false,
            8,
            W,
            H,
            W * 3,
        )
        .save_to_bufferv("png", &[])
        .unwrap();
        let mut frame = PhotoFrame {
            at_ms: now_ms(),
            viewport: [1298, 658],
            masks: vec![[1250, 310, 48, 29]],
            keys: vec![1],
            token: "fixture".into(),
        };
        let masked = mask_png(raw.clone(), &frame).unwrap();
        let result = Pixbuf::from_read(std::io::Cursor::new(masked)).unwrap();
        let bytes = result.read_pixel_bytes();
        let pixel =
            |x, y| &bytes.as_ref()[((y * W + x) * 3) as usize..((y * W + x) * 3 + 3) as usize];
        assert_eq!(pixel(10, 10), &[255, 255, 255]);
        assert_eq!(pixel(W - 3, 290), &[31, 34, 40]);
        frame.viewport[1] = 764;
        assert_eq!(mask_png(raw, &frame).unwrap_err(), "viewport_mismatch");
    }

    #[test]
    fn window_capture_checks_privacy_account_restart_sequence_and_deadline() {
        let dir = std::env::temp_dir().join(format!(
            "hub-window-capture-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let run = control(&dir, 1, "start").unwrap().unwrap();
        assert!(run.active);
        assert_eq!(run.deadline_ms - run.start_ms, DAY_MS);
        assert_eq!(
            control(&dir, 1, "start").unwrap().unwrap().start_ms,
            run.start_ms
        );
        let doc = "98ac6bb755b9484683a617c097e1a2fa";
        let mut batch = json!({"op":"batch","run":run.start_ms,"document":doc,"sequence":0,
            "events":[{"event":"document_start","observed_ms":run.start_ms + 1,"viewport":[800,600],"visible":true}]});
        batch["events"][0]["raw_text"] = json!("private");
        assert_eq!(
            accept(&dir, 1, &batch, run.start_ms + 1).unwrap()["accepted"],
            false
        );
        batch["events"][0]
            .as_object_mut()
            .unwrap()
            .remove("raw_text");
        assert!(accept(&dir, 2, &batch, run.start_ms + 2).unwrap().is_null());
        assert_eq!(
            accept(&dir, 1, &batch, run.start_ms + 3).unwrap()["accepted"],
            true
        );
        batch["events"] = json!([{"event":"heartbeat","observed_ms":run.start_ms + GAP_MS,"viewport":[800,600],"visible":false,"dropped":0}]);
        batch["sequence"] = json!(2);
        assert_eq!(
            accept(&dir, 1, &batch, run.start_ms + GAP_MS + 1).unwrap()["accepted"],
            true
        );
        assert_eq!(
            accept(&dir, 1, &batch, run.deadline_ms).unwrap()["accepted"],
            false
        );
        let journal = fs::read_to_string(run.file).unwrap();
        assert!(!journal.contains("private") && !journal.contains(doc));
        let rows: Vec<Value> = journal
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[2]["coverage_gap"]["reason"], "batch_missing");
        assert_eq!(rows[3]["reason"], "expired");
        fs::remove_dir_all(dir).unwrap();
    }
}
