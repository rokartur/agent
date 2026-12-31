//! Work that waits, on the main thread: the web pages' engines live there alone.

use ade_host::shell::AppHandle;

#[derive(Clone)]
pub struct Turns(AppHandle);

impl Turns {
    pub fn new(host: &AppHandle) -> Turns {
        Turns(host.clone())
    }

    /// Runs `work` in later turns of the event loop. Called on the main thread.
    pub fn spawn(&self, work: impl Future<Output = ()> + 'static) {
        let host = self.0.clone();
        let schedule = move |step: async_task::Runnable| {
            let _ = host.run_on_main_thread(move || {
                step.run();
            });
        };
        let (first, task) = async_task::spawn_local(work, schedule);
        first.schedule();
        task.detach();
    }

    #[cfg(not(windows))]
    pub async fn wait(&self, time: std::time::Duration) {
        async_io::Timer::after(time).await;
    }
}
