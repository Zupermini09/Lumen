//! Fetching in the background without the pages having to care about threads.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use eframe::egui::Context;

use crate::jellyfin::ApiError;

type Fetched<T> = Result<T, ApiError>;

/// Something from the server. Keeps showing what it has while a newer version is on its way.
pub struct Loader<T> {
    value: Option<Fetched<T>>,
    pending: Option<Receiver<Fetched<T>>>,
}

impl<T> Default for Loader<T> {
    fn default() -> Self {
        Self { value: None, pending: None }
    }
}

impl<T: Send + 'static> Loader<T> {
    pub fn start(ctx: &Context, fetch: impl FnOnce() -> Fetched<T> + Send + 'static) -> Self {
        let mut loader = Self::default();
        loader.reload(ctx, fetch);
        loader
    }

    pub fn reload(&mut self, ctx: &Context, fetch: impl FnOnce() -> Fetched<T> + Send + 'static) {
        let (send, receive) = channel();
        self.pending = Some(receive);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = send.send(fetch());
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self) {
        let Some(pending) = &self.pending else { return };
        match pending.try_recv() {
            Ok(fetched) => {
                self.pending = None;
                // A failed refresh is no reason to take away what is on screen.
                if fetched.is_ok() || !matches!(self.value, Some(Ok(_))) || matches!(fetched, Err(ApiError::SignedOut)) {
                    self.value = Some(fetched);
                }
            }
            Err(TryRecvError::Disconnected) => {
                self.pending = None;
                self.value.get_or_insert(Err(ApiError::BadAnswer("worker stopped".into())));
            }
            Err(TryRecvError::Empty) => {}
        }
    }

    pub fn get(&mut self) -> Option<&mut T> {
        self.poll();
        self.value.as_mut().and_then(|v| v.as_mut().ok())
    }

    pub fn error(&mut self) -> Option<&ApiError> {
        self.poll();
        self.value.as_ref().and_then(|v| v.as_ref().err())
    }

    pub fn loading(&self) -> bool {
        self.pending.is_some()
    }

    /// Hands the result over; the loader is empty afterwards.
    pub fn take(&mut self) -> Option<Fetched<T>> {
        self.poll();
        self.value.take()
    }

    pub fn take_ready(&mut self) -> Option<T> {
        self.poll();
        if matches!(self.value, Some(Ok(_))) { self.value.take().and_then(Result::ok) } else { None }
    }
}
