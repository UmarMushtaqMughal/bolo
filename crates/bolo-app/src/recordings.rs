//! Lets a page play the recording of a meeting. The page asks for it as for a file
//! on the web, piece by piece, so even two hours of sound start at once.

use std::sync::Arc;

use bolo_runtime::meeting;
use tauri::http::{header, Method, Request, Response, StatusCode};
use tauri::{Manager, UriSchemeContext, UriSchemeResponder, Wry};

use crate::state::{lock, AppState};

/// `recordingAddress` in ui/scripts/bridge.js makes addresses with it. What comes
/// after it is the id of an entry in the history.
pub const SCHEME: &str = "recording";
/// One answer is not longer than this, about half a minute of sound.
const LONGEST: u64 = 1 << 20;

pub fn serve(context: UriSchemeContext<'_, Wry>, request: Request<Vec<u8>>, responder: UriSchemeResponder) {
    if context.webview_label() != "main" || !matches!(*request.method(), Method::GET | Method::HEAD) {
        responder.respond(
            Response::builder()
                .status(StatusCode::FORBIDDEN)
                .body(Vec::<u8>::new())
                .unwrap(),
        );
        return;
    }
    let app = context.app_handle().clone();
    std::thread::spawn(move || {
        let answer = answer(&app.state::<Arc<AppState>>(), &request);
        let nothing = || Response::builder().status(StatusCode::NOT_FOUND).body(Vec::new());
        if let Ok(answer) = answer.map_or_else(nothing, Ok) {
            responder.respond(answer);
        }
    });
}

fn answer(state: &AppState, request: &Request<Vec<u8>>) -> Option<Response<Vec<u8>>> {
    let id = request.uri().path().trim_matches('/').parse().ok()?;
    let entry = lock(&state.history).get(id).ok()??;
    let mut sound = meeting::listen(&state.paths, &entry)?;
    let size = sound.size();
    let head = request.method() == Method::HEAD;
    let response = Response::builder()
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::CONTENT_TYPE, "audio/wav")
        .header(header::ACCEPT_RANGES, "bytes");
    let (first, last) = if let Some(range) = request.headers().get(header::RANGE) {
        let Some(part) = range.to_str().ok().and_then(|range| part(range, size)) else {
            return response
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{size}"))
                .body(Vec::new())
                .ok();
        };
        part
    } else {
        (0, if head { size } else { size.min(LONGEST) }.checked_sub(1)?)
    };
    let len = last - first + 1;
    let response = if len < size || request.headers().contains_key(header::RANGE) {
        response
            .status(StatusCode::PARTIAL_CONTENT)
            .header(header::CONTENT_RANGE, format!("bytes {first}-{last}/{size}"))
    } else {
        response.status(StatusCode::OK)
    };
    let body = if head {
        Vec::new()
    } else {
        sound.read(first, len as usize).ok()?
    };
    response.header(header::CONTENT_LENGTH, len).body(body).ok()
}

/// The first and the last byte of the answer to `bytes=100-` or `bytes=100-199`.
fn part(range: &str, size: u64) -> Option<(u64, u64)> {
    let (from, to) = range.strip_prefix("bytes=")?.split(',').next()?.split_once('-')?;
    let last = size.checked_sub(1)?;
    let (first, wanted) = if from.is_empty() {
        // The last so many bytes.
        (size.saturating_sub(to.parse().ok()?), last)
    } else {
        (
            from.parse().ok()?,
            if to.is_empty() { last } else { to.parse().ok()? },
        )
    };
    (first <= last && first <= wanted)
        .then(|| (first, wanted.min(last).min(first.saturating_add(LONGEST - 1))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_browser_gets_the_part_it_asks_for() {
        assert_eq!(part("bytes=0-", 1_000), Some((0, 999)));
        assert_eq!(part("bytes=0-1", 1_000), Some((0, 1)));
        assert_eq!(part("bytes=200-5000", 1_000), Some((200, 999)));
        assert_eq!(part("bytes=-44", 1_000), Some((956, 999)));
        assert_eq!(part("bytes=100-199, 300-399", 1_000), Some((100, 199)));
        let size = 50 * LONGEST;
        assert_eq!(part("bytes=7-", size), Some((7, 7 + LONGEST - 1)));
        for wrong in [
            "bytes=1000-",
            "bytes=9-5",
            "lines=1-2",
            "bytes=x-",
            "bytes=5-x",
            "bytes=-0",
            "bytes",
        ] {
            assert_eq!(part(wrong, 1_000), None, "{wrong}");
        }
        assert_eq!(part("bytes=0-", 0), None);
    }
}
