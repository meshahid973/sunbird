//! Same-directory replacement for runtime JSON files.

use std::{
   fs::{self, OpenOptions},
   io::{self, ErrorKind, Write as _},
   path::Path,
   sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// Keep the old file until a complete replacement has been written and synced.
pub fn write_if_changed(path: &Path, bytes: &[u8]) -> io::Result<()> {
   match fs::read(path) {
      Ok(old) if old == bytes => return Ok(()),
      Ok(_) => {},
      Err(err) if err.kind() == ErrorKind::NotFound => {},
      Err(err) => return Err(err),
   }
   replace(path, bytes)
}

pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
   if let Some(parent) = path.parent() {
      fs::create_dir_all(parent)?;
   }
   let (tmp, mut file) = loop {
      let id = NEXT.fetch_add(1, Ordering::Relaxed);
      let tmp = path.with_file_name(format!(".sunbird-{}-{id}.tmp", std::process::id()));
      let mut options = OpenOptions::new();
      options.write(true).create_new(true);
      #[cfg(unix)]
      {
         use std::os::unix::fs::OpenOptionsExt as _;
         options.mode(0o600);
      }
      match options.open(&tmp) {
         Ok(file) => break (tmp, file),
         Err(err) if err.kind() == ErrorKind::AlreadyExists => {},
         Err(err) => return Err(err),
      }
   };
   let result = file.write_all(bytes).and_then(|()| file.sync_all());
   drop(file);
   let result = result.and_then(|()| fs::rename(&tmp, path));
   if result.is_err() {
      let _ = fs::remove_file(&tmp);
   }
   result
}

#[cfg(test)]
mod tests {
   use super::*;

   fn dir() -> std::path::PathBuf {
      let id = NEXT.fetch_add(1, Ordering::Relaxed);
      let stamp = std::time::SystemTime::now()
         .duration_since(std::time::UNIX_EPOCH)
         .unwrap()
         .as_nanos();
      let path = std::env::temp_dir().join(format!(
         "sunbird-storage-{}-{stamp}-{id}",
         std::process::id()
      ));
      fs::create_dir(&path).unwrap();
      path
   }

   #[test]
   fn replaces_and_skips_identical_data() {
      let dir = dir();
      let path = dir.join("data.json");
      write_if_changed(&path, b"{}").unwrap();
      let modified = fs::metadata(&path).unwrap().modified().unwrap();
      write_if_changed(&path, b"{}").unwrap();
      assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), modified);
      write_if_changed(&path, br#"{"key":1}"#).unwrap();
      assert_eq!(fs::read(&path).unwrap(), br#"{"key":1}"#);
      assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
      fs::remove_dir_all(dir).unwrap();
   }

   #[test]
   fn failed_replacement_keeps_destination_and_removes_temporary_file() {
      let dir = dir();
      let path = dir.join("data.json");
      fs::create_dir(&path).unwrap();
      fs::write(path.join("existing"), b"keep").unwrap();
      assert!(replace(&path, b"new").is_err());
      assert_eq!(fs::read(path.join("existing")).unwrap(), b"keep");
      assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
      fs::remove_dir_all(dir).unwrap();
   }
}
