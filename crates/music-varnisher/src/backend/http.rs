//! Polite requests to free services: spaced apart, and repeated if the service is busy.

use std::{
    sync::{LazyLock, Mutex},
    thread,
    time::{Duration, Instant},
};

use reqwest::{
    StatusCode,
    blocking::{Client, Response},
    header::RETRY_AFTER,
};

use crate::backend::album_lookup::ErrorType;

/// The services require an identifying User-Agent with a way to contact the developer.
const USER_AGENT: &str = concat!(
    "music-varnisher/",
    env!("CARGO_PKG_VERSION"),
    " ( https://github.com/georgefkd/music-varnisher )"
);
const TIMEOUT: Duration = Duration::from_secs(30);
/// Services often answer that they are busy, even when requests are properly spaced.
const MAX_ATTEMPTS: u32 = 6;
const MAX_RETRY_DELAY: Duration = Duration::from_secs(10);

/// Shared, so the connections stay open between the searches.
static CLIENT: LazyLock<Result<Client, String>> = LazyLock::new(|| {
    Client::builder()
        .user_agent(USER_AGENT)
        .timeout(TIMEOUT)
        .build()
        .map_err(|e| e.to_string())
});

pub(crate) fn client() -> Result<&'static Client, ErrorType> {
    Ok(CLIENT.as_ref().map_err(|e| e.clone())?)
}

pub(crate) struct Service {
    min_time_between_requests: Duration,
    /// When the last request finished. Held during a request, so requests stay
    /// spaced apart even if made from several threads.
    last_request: Mutex<Option<Instant>>,
}

impl Service {
    pub(crate) const fn new(min_time_between_requests: Duration) -> Self {
        Self {
            min_time_between_requests,
            last_request: Mutex::new(None),
        }
    }

    /// The status still has to be checked.
    pub(crate) fn get(&self, url: &str, query: &[(&str, &str)]) -> Result<Response, ErrorType> {
        let client = client()?;
        let mut last_request = self.last_request.lock().unwrap_or_else(|e| e.into_inner());
        let mut attempt = 1;
        loop {
            if let Some(last) = *last_request {
                thread::sleep(
                    self.min_time_between_requests
                        .saturating_sub(last.elapsed()),
                );
            }
            let result = client.get(url).query(query).send();
            *last_request = Some(Instant::now());

            let response = result?;
            let is_busy = matches!(
                response.status(),
                StatusCode::SERVICE_UNAVAILABLE | StatusCode::TOO_MANY_REQUESTS
            );
            if !is_busy || attempt == MAX_ATTEMPTS {
                return Ok(response);
            }

            let requested_delay = response
                .headers()
                .get(RETRY_AFTER)
                .and_then(|v| v.to_str().ok()?.parse().ok())
                .map(Duration::from_secs);
            // Asking again before that could get the user banned
            if requested_delay.is_some_and(|d| d > MAX_RETRY_DELAY) {
                return Ok(response);
            }
            let delay = requested_delay.unwrap_or(Duration::from_secs(1 << (attempt - 1)));
            thread::sleep(delay.min(MAX_RETRY_DELAY));
            attempt += 1;
        }
    }
}
