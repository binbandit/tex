use std::fs::{File, Permissions};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt};

use anyhow::{Context, Result, ensure};
use rustix::fs::{self, AtFlags, Mode, OFlags, RenameFlags};

use super::{Workspace, check_text, file_path, open_file, read_text};
use crate::{Change, EditFile, Outcome, WriteFile, check_cancelled};

impl Workspace<'_> {
    pub(crate) fn edit(&self, args: EditFile) -> Result<Outcome> {
        let path = file_path(&args.path)?;
        ensure!(!args.old_text.is_empty(), "old_text must not be empty");
        check_text(&args.old_text)?;
        check_text(&args.new_text)?;

        let original = self.original(&path)?;
        let start = original
            .text
            .find(&args.old_text)
            .context("old_text not found")?;
        ensure!(
            original.text.rfind(&args.old_text) == Some(start),
            "old_text is ambiguous"
        );
        let mut after = original.text.clone();
        after.replace_range(start..start + args.old_text.len(), &args.new_text);
        self.save(path, Some(original), after)
    }

    pub(crate) fn write(&self, args: WriteFile) -> Result<Outcome> {
        let path = file_path(&args.path)?;
        let original = match args.expected_content {
            Some(expected) => Some(self.expected(&path, &expected)?),
            None => None,
        };
        self.save(path, original, args.content)
    }

    pub(crate) fn revert(&self, change: &Change) -> Result<()> {
        let path = file_path(&change.path)?;
        let original = self.expected(&path, &change.after)?;
        let (dir, name) = self.parent(&path, false)?;
        if let Some(before) = &change.before {
            check_text(before)?;
            self.publish(&dir, name, Some(&original), before)
        } else {
            original.verify(&dir, name)?;
            fs::unlinkat(&dir, name, AtFlags::empty())?;
            Ok(())
        }
    }

    fn original(&self, path: &str) -> Result<Original> {
        let (dir, name) = self.parent(path, false)?;
        let file = open_file(&dir, name)?;
        file.try_lock().context("file is busy")?;
        let text = read_text(&file)?;
        Ok(Original { file, text })
    }

    fn expected(&self, path: &str, expected: &str) -> Result<Original> {
        let original = self.original(path)?;
        ensure!(
            original.text == expected,
            "file contents changed, refusing to overwrite"
        );
        Ok(original)
    }

    fn save(&self, path: String, original: Option<Original>, after: String) -> Result<Outcome> {
        check_text(&after)?;
        let (dir, name) = self.parent(&path, original.is_none())?;
        self.publish(&dir, name, original.as_ref(), &after)?;
        let before = original.map(|original| original.text);
        Ok(Outcome {
            output: format!("Wrote {} bytes to {path}", after.len()),
            failed: false,
            change: Some(Change {
                path,
                before,
                after,
            }),
        })
    }

    fn publish(
        &self,
        dir: &File,
        name: &str,
        original: Option<&Original>,
        text: &str,
    ) -> Result<()> {
        let temp = format!(".tex-tmp-{:016x}", getrandom::u64()?);
        let flags =
            OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
        let mut file = File::from(fs::openat(dir, &temp, flags, Mode::RUSR | Mode::WUSR)?);
        let result = (|| -> Result<()> {
            file.write_all(text.as_bytes())?;
            if let Some(original) = original {
                let mode = original.file.metadata()?.mode() & 0o777;
                file.set_permissions(Permissions::from_mode(mode))?;
            }
            file.sync_all()?;
            check_cancelled(self.cancel)?;
            if let Some(original) = original {
                original.verify(dir, name)?;
                fs::renameat(dir, &temp, dir, name)?;
            } else {
                fs::renameat_with(dir, &temp, dir, name, RenameFlags::NOREPLACE).context(
                    "cannot create file, use expected_content to replace an existing file",
                )?;
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::unlinkat(dir, &temp, AtFlags::empty());
        }
        result
    }
}

// Hold the advisory lock until publication. Also re-open the name to catch
// replacements and in-place changes by editors that do not take the lock.
struct Original {
    file: File,
    text: String,
}

impl Original {
    fn verify(&self, dir: &File, name: &str) -> Result<()> {
        let current = open_file(dir, name)?;
        let old = self.file.metadata()?;
        let new = current.metadata()?;
        ensure!(
            old.dev() == new.dev() && old.ino() == new.ino() && read_text(&current)? == self.text,
            "file changed during update"
        );
        Ok(())
    }
}
