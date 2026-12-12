//! The way from the window to the core service.
//!
//! The core crate does its network and disk work on its own tokio runtime.
//! GPUI runs the window on its own executor. `Backend::run` starts a piece
//! of work on the first and hands back a future the second can await.

use std::future::Future;

use bb_core::paths::DataDirs;
use bb_core::{Result, Service, ServiceEvent};
use tokio::sync::mpsc::UnboundedReceiver;

#[derive(Clone)]
pub struct Backend {
    service: Service,
    /// Where the list of releases is read from.
    update_url: String,
}

impl Backend {
    /// Starts the core service on the folders of this machine.
    pub fn start(dirs: DataDirs) -> Result<(Backend, UnboundedReceiver<ServiceEvent>)> {
        let (service, events) = Service::start(dirs)?;
        Ok((Backend::from_service(service), events))
    }

    pub fn from_service(service: Service) -> Backend {
        Backend {
            service,
            update_url: bb_core::update::RELEASES_API.to_owned(),
        }
    }

    /// Reads the list of releases from another address. For tests and the
    /// demo, which must not ask GitHub.
    pub fn with_update_url(mut self, url: String) -> Backend {
        self.update_url = url;
        self
    }

    pub fn update_url(&self) -> &str {
        &self.update_url
    }

    pub fn service(&self) -> &Service {
        &self.service
    }

    /// Runs `work` on the core runtime. The answer is `None` when the work
    /// panicked or the service was shut down under it.
    pub fn run<T, Fut, Work>(
        &self,
        work: Work,
    ) -> impl Future<Output = Option<T>> + 'static + use<T, Fut, Work>
    where
        T: Send + 'static,
        Fut: Future<Output = T> + Send + 'static,
        Work: FnOnce(Service) -> Fut + Send + 'static,
    {
        let service = self.service.clone();
        let job = self.service.spawn(async move { work(service).await });
        async move { job.await.ok() }
    }
}

#[cfg(test)]
mod tests {
    use bb_core::client::Paging;
    use gpui::TestAppContext;

    use crate::store::testing::{Fixture, wait};

    #[gpui::test]
    fn work_runs_on_the_core_runtime_and_its_result_comes_back(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let job = f
            .backend
            .run(|s| async move { s.chats_list(&Paging::default(), &[]).await });
        let chats = wait(cx, job)
            .expect("the work was lost")
            .expect("the call failed");
        assert_eq!(chats["items"].as_array().unwrap().len(), 2);
    }

    #[gpui::test]
    fn work_that_panics_is_an_empty_answer_not_a_crash(cx: &mut TestAppContext) {
        let f = Fixture::start(cx);
        let job = f.backend.run(|_| async move {
            if true {
                panic!("on purpose");
            }
            1_u32
        });
        assert_eq!(wait(cx, job), None);
    }
}
