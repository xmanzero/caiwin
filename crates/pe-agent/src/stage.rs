//! Vùng tạm: nơi chứa job.json, state.json, nhật ký và file cài.
use caiwin_core::job::{Job, STAGE_DIR, State};
use caiwin_winsys::volume;
use std::{fs::{self, File, OpenOptions}, io::Write, path::PathBuf, sync::Mutex};

pub struct Stage { pub volume: String, pub dir: PathBuf, log: Mutex<File> }

impl Stage {
    /// Phải có đúng một vùng tạm. Nhiều hơn một thì không đoán.
    pub fn open() -> Result<Self, String> {
        let found: Vec<_> = volume::all().into_iter().filter(|v| volume::exists(v, &format!("{STAGE_DIR}\\job.json"))).collect();
        let [volume] = found.as_slice() else { return Err(format!("cần đúng 1 vùng tạm, tìm thấy {}", found.len())); };
        let root = volume::ensure_letter(volume).map_err(|e| format!("gắn ký tự ổ cho vùng tạm: {e}"))?;
        let dir = PathBuf::from(root).join(STAGE_DIR);
        let log = OpenOptions::new().create(true).append(true).open(dir.join("caiwin.log")).map_err(|e| format!("mở nhật ký: {e}"))?;
        Ok(Self { volume: volume.clone(), dir, log: Mutex::new(log) })
    }

    pub fn log(&self, line: &str) {
        let mut f = self.log.lock().unwrap_or_else(|e| e.into_inner());
        let _ = f.write_all(format!("[caiwin] {line}\r\n").as_bytes()).and_then(|_| f.sync_all());
    }

    pub fn job(&self) -> Result<Job, String> {
        Job::parse(&fs::read_to_string(self.dir.join("job.json")).map_err(|e| format!("đọc job.json: {e}"))?)
    }

    /// Không có file: lần chạy đầu. File hỏng: báo lỗi, không coi như lần đầu.
    pub fn state(&self) -> Result<State, String> {
        match fs::read_to_string(self.dir.join("state.json")) {
            Ok(t) => serde_json::from_str(&t).map_err(|e| format!("state.json hỏng: {e}")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(State::default()),
            Err(e) => Err(format!("đọc state.json: {e}")),
        }
    }

    /// Ghi ra file mới, đẩy xuống đĩa rồi mới thay file cũ: mất điện giữa chừng không làm hỏng.
    pub fn save(&self, state: &State) -> Result<(), String> {
        let (tmp, real) = (self.dir.join("state.new"), self.dir.join("state.json"));
        let write = || -> std::io::Result<()> {
            let mut f = File::create(&tmp)?;
            f.write_all(&serde_json::to_vec(state)?)?;
            f.sync_all()?;
            fs::rename(&tmp, &real)
        };
        write().and_then(|_| volume::flush(&self.volume)).map_err(|e| format!("ghi state.json: {e}"))
    }
}
