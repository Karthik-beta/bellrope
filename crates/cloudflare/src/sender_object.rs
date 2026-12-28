//! What a sender's request goes through before it reaches its alert, and the count of each sender's alerts.

use crate::engine_object::{number, plan, post, post_text, route, to_store};
use crate::log;
use crate::senders::{find_sender, read_senders, read_text, Allowance, NOT_SAVED, TEXT_BYTES};
use worker::js_sys::{Reflect, Uint8Array};
use worker::wasm_bindgen::JsCast;
use worker::wasm_bindgen_futures::JsFuture;
use worker::web_sys::ReadableStreamDefaultReader;
use worker::{
    console_log, durable_object, wasm_bindgen, Date, DurableObject, Env, Error, Method, Request, Response, Result,
    State,
};

/// Answers a request to `/pager/`.
///
/// Reading and resolving aren't limited. Reading stores nothing, and an alert can be resolved only once for
/// each time it was started, so a sender over its limit can still end what it began.
pub async fn receive(request: Request, env: &Env) -> Result<Response> {
    let path = request.path();
    // An object that can't start or save fails here, and the sender must know why (KEEP-8).
    answer(request, env).await.or_else(|error| {
        let key = route(&path).map_or("", |(key, _)| key);
        console_log!("{}", log::entry(key, "senders", "request failed", &error.to_string()));
        Response::error(NOT_SAVED, 500)
    })
}

async fn answer(request: Request, env: &Env) -> Result<Response> {
    let list = env.secret("SENDERS").map(|list| list.to_string());
    let senders = match read_senders(&list.unwrap_or_default()) {
        Ok(senders) => senders,
        Err(error) => {
            refuse(&error);
            return Response::error("the list of senders is wrong, so nothing was accepted", 500);
        }
    };
    let given = request.headers().get("Authorization")?.unwrap_or_default();
    let Some(sender) = find_sender(&senders, given.strip_prefix("Bearer ").unwrap_or_default()) else {
        return Response::error("the secret is missing or wrong", 401);
    };
    let path = request.path();
    let Some((key, wish)) = route(&path) else {
        return Response::error("a key is 1 to 64 letters, digits or hyphens", 400);
    };
    // Only the check each minute may wake an alert, and it doesn't come this way.
    if !matches!(wish, "" | "resolve") {
        return Response::error("not found", 404);
    }
    let alert = env.durable_object("PAGER")?.get_by_name(key)?;
    if request.method() != Method::Post || !wish.is_empty() {
        return alert.fetch_with_request(request).await;
    }
    let text = match read_text(body(&request).await?) {
        Ok(text) => text,
        Err((status, reason)) => return Response::error(reason, status),
    };
    if cfg!(feature = "test-faults") && key.starts_with("uncounted-") {
        return Err(Error::JsError("deliberate failure to start an object".into()));
    }
    let count = env.durable_object("SENDER_COUNTS")?.get_by_name(&sender.name)?;
    let counted = post(&count, "/").await?;
    if counted.status_code() != 200 {
        return Ok(counted);
    }
    post_text(&alert, &path, &text).await
}

/// The body, or as much of it as shows that it is too long.
async fn body(request: &Request) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let Some(stream) = request.inner().body() else {
        return Ok(bytes);
    };
    let reader: ReadableStreamDefaultReader = stream.get_reader().unchecked_into();
    while bytes.len() <= TEXT_BYTES {
        let part = JsFuture::from(reader.read()).await?;
        if Reflect::get(&part, &"done".into())?.is_truthy() {
            return Ok(bytes);
        }
        bytes.extend(Uint8Array::new(&Reflect::get(&part, &"value".into())?).to_vec());
    }
    JsFuture::from(reader.cancel()).await?;
    Ok(bytes)
}

/// Counts the alerts that one sender starts. Its name is the sender's, so an old and a new secret share it.
/// Storing it costs one row for each start, and keeps the limit when Cloudflare drops the object from memory.
#[durable_object]
pub struct SenderCount {
    state: State,
    env: Env,
}

impl DurableObject for SenderCount {
    fn new(state: State, env: Env) -> Self {
        Self { state, env }
    }

    // Cloudflare delivers no other request while this one waits for storage, so none is counted twice or missed.
    async fn fetch(&self, _request: Request) -> Result<Response> {
        let storage = self.state.storage();
        // A count that can't be read must not stop an alert, so it starts again.
        let saved = storage.get::<f64>("full_ms").await.ok().flatten();
        let full_ms = saved.and_then(|saved| number(&saved.into())).unwrap_or_default();
        let mut allowance = Allowance { full_ms };
        // With a wrong plan, the alert itself refuses to start and says why.
        let steps = plan(&self.env).map_or(0, |file| file.plan.waits_ms.len());
        let taken = allowance.take(Date::now().as_millis(), steps);
        if taken.is_ok() {
            storage.put_raw("full_ms", to_store(allowance.full_ms)?).await?;
        }
        let Err(wait_ms) = taken else {
            return Response::ok("");
        };
        let seconds = wait_ms.div_ceil(1_000);
        let reason = format!("this sender started too many alerts. Try again in {seconds} seconds");
        let mut refusal = Response::error(reason, 429)?;
        refusal.headers_mut().set("Retry-After", &seconds.to_string())?;
        Ok(refusal)
    }
}

fn refuse(error: &str) {
    let version = env!("CARGO_PKG_VERSION");
    console_log!(r#"{{"event":"senders","step":"refused","error":"SENDERS: {error}","version":"{version}"}}"#);
}
