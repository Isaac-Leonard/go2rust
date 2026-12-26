use std::{fs, io, path::Path};

pub trait VecExt<T> {
    fn map_into<R>(self) -> Vec<R>
    where
        R: From<T>;

    fn concat(self, other: Vec<T>) -> Vec<T>;
}

impl<T> VecExt<T> for Vec<T> {
    fn map_into<R>(self) -> Vec<R>
    where
        R: From<T>,
    {
        self.into_iter().map(Into::into).collect()
    }

    fn concat(mut self, other: Vec<T>) -> Vec<T> {
        self.extend(other);
        self
    }
}

// Source - https://stackoverflow.com/a/65192210
// Posted by Simon Buchan, modified by community. See post 'Timeline' for change history
// Retrieved 2026-12-27, License - CC BY-SA 4.0
pub fn copy_dir_all(src: impl AsRef<Path>, dst: impl AsRef<Path>) -> io::Result<()> {
    fs::create_dir_all(&dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        if ty.is_dir() {
            copy_dir_all(entry.path(), dst.as_ref().join(entry.file_name()))?;
        } else {
            fs::copy(entry.path(), dst.as_ref().join(entry.file_name()))?;
        }
    }
    Ok(())
}
