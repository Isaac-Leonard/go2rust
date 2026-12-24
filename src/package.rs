use std::{
    collections::HashMap,
    ffi::OsStr,
    path::PathBuf,
    sync::mpsc::{Sender, channel},
};

use gosyn::parse_file;

use crate::{
    ast::{File, Package},
    global_data::Settings,
    thread_pool::ThreadPool,
};

/// parse a directory recursively to packages
pub fn parse_project(
    dir_path: PathBuf,
    settings: &mut Settings,
) -> Result<HashMap<String, Package>, std::io::Error> {
    let thread_pool = ThreadPool::new(10);
    let mut result = HashMap::new();
    let (sender, recv) = channel();
    let count = parse_project_inner(dir_path, settings, &thread_pool, sender)?;
    for _ in 0..count {
        let (file, dir_path) = recv.recv().unwrap();
        result
            .entry(dir_path.to_str().unwrap().to_string())
            .or_insert(Package {
                name: file.pkg_name.clone(),
                path: dir_path,
                files: vec![],
            })
            .files
            .push(file);
    }
    Ok(result)
}

fn parse_project_inner(
    dir_path: PathBuf,
    settings: &mut Settings,
    thread_pool: &ThreadPool,
    sender: Sender<(File, PathBuf)>,
) -> Result<usize, std::io::Error> {
    let mut count = 0;
    let go = &OsStr::new("go");
    for file in std::fs::read_dir(&dir_path)? {
        let file = file?;
        let path = dbg!(file.path());
        if settings
            .exclude_files
            .contains(&path.canonicalize().unwrap())
        {
            continue;
        }
        if file.file_type()?.is_dir() {
            count += parse_project_inner(path, settings, thread_pool, sender.clone())?;
        } else if file.file_type()?.is_file() && path.extension() == Some(go) {
            let sender = sender.clone();
            let dir_path = dir_path.clone();
            thread_pool.execute(move || {
                let file = parse_file(&path).unwrap();
                sender.send((file.into(), dir_path.clone())).unwrap();
            });
            count += 1;
        }
    }

    Ok(count)
}
