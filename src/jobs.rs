//! Background work: run a computation on its own thread and receive its result as a message
//! on the UI thread, with a repaint requested so the result is handled promptly.

use eframe::egui;
use std::sync::mpsc;

/// Owns the channel that background work reports through.
pub struct Jobs<M> {
    tx: mpsc::Sender<M>,
    rx: mpsc::Receiver<M>,
    ctx: egui::Context,
}

/// Cloneable handle that lets running work send several messages.
pub struct Reporter<M> {
    tx: mpsc::Sender<M>,
    ctx: egui::Context,
}

impl<M> Clone for Reporter<M> {
    fn clone(&self) -> Self {
        Self { tx: self.tx.clone(), ctx: self.ctx.clone() }
    }
}

impl<M> Reporter<M> {
    /// Send `message` and request a repaint. A receiver that is gone is ignored.
    pub fn send(&self, message: M) {
        let _ = self.tx.send(message);
        self.ctx.request_repaint();
    }
}

impl<M: Send + 'static> Jobs<M> {
    pub fn new(ctx: egui::Context) -> Self {
        let (tx, rx) = mpsc::channel();
        Self { tx, rx, ctx }
    }

    /// Run `work` on a new thread and deliver its result as one message.
    pub fn spawn(&self, work: impl FnOnce() -> M + Send + 'static) {
        let reporter = self.sender();
        std::thread::spawn(move || reporter.send(work()));
    }

    /// A handle for work that reports more than once.
    pub fn sender(&self) -> Reporter<M> {
        Reporter { tx: self.tx.clone(), ctx: self.ctx.clone() }
    }

    /// The messages received so far, in the order they were sent. Does not block.
    pub fn drain(&self) -> impl Iterator<Item = M> + '_ {
        self.rx.try_iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawned_work_is_delivered() {
        let jobs = Jobs::new(egui::Context::default());
        let (done_tx, done_rx) = mpsc::channel();
        jobs.spawn(move || {
            let _ = done_tx.send(());
            7
        });
        done_rx.recv().unwrap();
        let mut got = vec![];
        while got.is_empty() {
            got.extend(jobs.drain());
            std::thread::yield_now();
        }
        assert_eq!(got, vec![7]);
    }

    #[test]
    fn reporter_delivers_in_order() {
        let jobs = Jobs::new(egui::Context::default());
        let reporter = jobs.sender();
        std::thread::spawn(move || {
            for n in 1..=3 {
                reporter.send(n);
            }
        })
        .join()
        .unwrap();
        assert_eq!(jobs.drain().collect::<Vec<_>>(), vec![1, 2, 3]);
    }
}
