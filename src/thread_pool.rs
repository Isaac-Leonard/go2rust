use std::{
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, Sender},
    },
    thread::{self, JoinHandle},
};

pub struct ThreadPool {
    workers: Vec<Worker>,
    sender: Sender<Task>,
}

impl ThreadPool {
    pub fn new(thread_count: usize) -> Self {
        let (sender, recv) = std::sync::mpsc::channel();
        let recv = Arc::new(Mutex::new(recv));
        let mut workers = Vec::with_capacity(thread_count);
        for i in 0..thread_count {
            workers.push(Worker::new(i, recv.clone()));
        }
        Self { workers, sender }
    }

    pub fn execute<F: FnOnce() + Send + 'static>(&self, task: F) {
        self.sender.send(Box::new(task)).unwrap();
    }
}

struct Worker {
    id: usize,
    handle: JoinHandle<()>,
}

impl Worker {
    pub fn new(id: usize, recv: Arc<Mutex<Receiver<Task>>>) -> Self {
        let handle = thread::Builder::new()
            .name(format!("thread_{id}"))
            .stack_size(32 * 16 * 16 * 1024)
            .spawn(move || {
                loop {
                    let task = recv.lock().unwrap().recv().unwrap();
                    task();
                }
            })
            .unwrap();
        Self { id, handle }
    }
}

type Task = Box<dyn FnOnce() + Send + 'static>;
