pub mod backups;
pub mod settings;
pub mod spaces;

pub use settings::Settings;

use std::io::Write;
use std::path::Path;

pub fn write_file(path: &Path, text: &str) -> std::io::Result<()> {
    let mut new = path.as_os_str().to_owned();
    new.push(".new");
    let new = Path::new(&new);
    let mut file = std::fs::File::create(new)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(new, path)
}
