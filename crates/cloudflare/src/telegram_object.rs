//! Requests to and from Telegram, and the one place that knows how to reach each person.
//!
//! Nothing private goes into a log: no address, because it holds the bot's token, and so no error of a request either.

use crate::engine_object::post_text;
use crate::log;
use crate::plan_file::good_name;
use crate::senders::is_owner;
use crate::telegram::{
    connect, connected, from_telegram, invite, read_update, remove, reply, Book, Button, Call, Outcome, Update,
};
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use worker::js_sys::{global, Function, Reflect, Uint8Array};
use worker::wasm_bindgen::JsCast;
use worker::{
    console_log, durable_object, wasm_bindgen, web_sys, AbortSignal, Date, DurableObject, Env, Error, Fetch, Headers,
    Method, Request, RequestInit, Response, Result, State, Storage,
};

/// No answer within this time counts as a refusal (TEL-4).
const TIMEOUT_MS: u32 = 10_000;

/// Reads something that is stored as JSON. The error says only what it was, because JSON's own errors repeat its content.
pub async fn stored<T: DeserializeOwned>(storage: &Storage, name: &str) -> Result<Option<T>> {
    let Some(text) = storage.get::<String>(name).await? else {
        return Ok(None);
    };
    let unreadable = |_| Error::RustError(format!("the saved {name} can't be read"));
    serde_json::from_str(&text).map(Some).map_err(unreadable)
}

/// Sends something to Telegram, and returns the answer if it was a good one. Any other is logged.
pub async fn tell(env: &Env, key: &str, call: Call) -> Option<String> {
    let method = call.method;
    let problem = match request(env, call).await {
        Ok((200, answer)) => return Some(answer),
        Ok((status, _)) => format!("{method} got status {status}"),
        // The error itself could hold the address, and so the token.
        Err(_) => format!("{method} got no answer"),
    };
    write_log(key, "not sent", &problem);
    None
}

async fn request(env: &Env, Call { method, body }: Call) -> Result<(u16, String)> {
    let (url, token) = (env.var("TELEGRAM_URL")?, env.secret("TELEGRAM_TOKEN")?);
    let headers = Headers::new();
    headers.set("Content-Type", "application/json")?;
    let mut init = RequestInit::new();
    init.with_method(Method::Post)
        .with_headers(headers)
        .with_body(Some(body.into()));
    let request = Request::new_with_init(&format!("{url}/bot{token}/{method}"), &init)?;
    let timeout = AbortSignal::from(web_sys::AbortSignal::timeout_with_u32(TIMEOUT_MS));
    let mut answer = Fetch::Request(request).send_with_signal(&timeout).await?;
    Ok((answer.status_code(), answer.text().await?))
}

fn write_log(key: &str, step: &str, error: &str) {
    console_log!("{}", log::entry(key, "telegram", step, error));
}

/// Answers a request to `/telegram`. Any status but 200 makes Telegram send the same thing again.
pub async fn receive(mut request: Request, env: &Env) -> Result<Response> {
    let secret = env.secret("TELEGRAM_SECRET").map(|secret| secret.to_string());
    let given = request.headers().get("X-Telegram-Bot-Api-Secret-Token")?;
    if !from_telegram(given.as_deref(), &secret.unwrap_or_default()) {
        return Response::error("the secret is missing or wrong", 401);
    }
    let body = request.text().await?;
    match read_update(&body) {
        Some(Update::Press { query, button, .. }) => {
            let answer = match button {
                Some(button) => give_to_alert(env, &button, &body).await?,
                None => None,
            };
            match answer {
                Some(200) => {}
                Some(_) => return Response::error("the answer can't be saved", 500),
                None => {
                    tell(env, "", reply(&query, Outcome::Old)).await;
                }
            }
        }
        Some(Update::Text { person, .. }) => match ask(env, "/connect", &body).await?.status_code() {
            200 => {
                tell(env, "", connected(person)).await;
            }
            // Not a code, or an old one. No reply, so that strangers can't make the bot talk.
            404 => {}
            _ => return Response::error("the person can't be saved", 500),
        },
        None => {}
    }
    Response::ok("")
}

/// Gives a press to the alert that the button names, and returns the status. `None` means that there is no such alert.
async fn give_to_alert(env: &Env, button: &Button, body: &str) -> Result<Option<u16>> {
    let alerts = env.durable_object("PAGER")?;
    let Ok(id) = alerts.id_from_string(&button.object_id()) else {
        return Ok(None);
    };
    // Every other request names the alert by its key, so this asks for it first.
    let mut found = id.get_stub()?.fetch_with_str("https://object/key").await?;
    match found.status_code() {
        200 => {}
        404 => return Ok(None),
        status => return Ok(Some(status)),
    }
    let key = found.text().await?;
    let pressed = post_text(&alerts.get_by_name(&key)?, &format!("/pager/{key}/press"), body).await?;
    Ok(Some(pressed.status_code()))
}

/// Answers what only the owner may ask: `/invite`, a code for a person (TEL-6), `/remove`, to forget one, and
/// `/people`, the names of who is connected (TEL-7). A name is in the body and not in the address, because addresses
/// end up in logs.
pub async fn from_owner(mut request: Request, env: &Env) -> Result<Response> {
    let [owner, senders] = ["OWNER_SECRET", "SENDERS"].map(|name| {
        let secret = env.secret(name).map(|secret| secret.to_string());
        secret.unwrap_or_default()
    });
    let given = request.headers().get("Authorization")?.unwrap_or_default();
    match is_owner(given.strip_prefix("Bearer ").unwrap_or_default(), &owner, &senders) {
        Ok(true) => {}
        Ok(false) => return Response::error("the secret is missing or wrong", 401),
        Err(problem) => {
            write_log("", "OWNER_SECRET is wrong", problem);
            return Response::error("OWNER_SECRET is wrong, and the log says why", 500);
        }
    }
    if request.method() != Method::Post {
        return Response::error("method not allowed", 405);
    }
    let path = request.path();
    let name = request.text().await?;
    let name = name.trim();
    if path != "/people" && !good_name(name) {
        return Response::error("the body must be a name as in the plan, such as alex", 400);
    }
    ask(env, &path, name).await
}

/// The chat numbers of the people with these names. Whoever hasn't connected is missing.
pub async fn chats(env: &Env, names: &[String]) -> Result<BTreeMap<String, i64>> {
    let mut answer = ask(env, "/chats", &serde_json::to_string(names)?).await?;
    let unreadable = |_| Error::RustError("the list of people can't be read".into());
    serde_json::from_str(&answer.text().await?).map_err(unreadable)
}

async fn ask(env: &Env, path: &str, body: &str) -> Result<Response> {
    post_text(&env.durable_object("PEOPLE")?.get_by_name("all")?, path, body).await
}

/// How to reach each person. There is one object, and only the Worker and the alerts can ask it.
#[durable_object]
pub struct People {
    state: State,
}

impl DurableObject for People {
    fn new(state: State, _env: Env) -> Self {
        Self { state }
    }

    async fn fetch(&self, mut request: Request) -> Result<Response> {
        // First, because another request could run while this one waits for its body.
        let body = request.text().await?;
        let storage = self.state.storage();
        let mut book: Book = stored(&storage, "people").await?.unwrap_or_default();
        let now_ms = Date::now().as_millis();
        let answer = match request.path().as_str() {
            "/chats" => {
                let names: Vec<String> = serde_json::from_str(&body).unwrap_or_default();
                book.chats.retain(|name, _| names.contains(name));
                return Response::ok(serde_json::to_string(&book.chats)?);
            }
            "/invite" => invite(&mut book.waiting, &body, random()?, now_ms),
            // Only the names. A chat number never leaves this object for the owner.
            "/people" => return Response::ok(serde_json::to_string(&book.chats.keys().collect::<Vec<_>>())?),
            "/remove" => {
                if !remove(&mut book, &body) {
                    return Response::error(format!("{body} isn't connected, so nothing was changed"), 404);
                }
                "removed".into()
            }
            "/connect" => {
                let Some(Update::Text { person, text }) = read_update(&body) else {
                    return Response::error("not a text", 404);
                };
                let Some(name) = connect(&mut book.waiting, &text, now_ms) else {
                    return Response::error("not a code", 404);
                };
                book.chats.insert(name, person);
                String::new()
            }
            _ => return Response::error("not found", 404),
        };
        storage.put("people", serde_json::to_string(&book)?).await?;
        Response::ok(answer)
    }
}

/// Bytes from Cloudflare's secure source.
fn random() -> Result<[u8; 16]> {
    let crypto = Reflect::get(&global(), &"crypto".into())?;
    let fill: Function = Reflect::get(&crypto, &"getRandomValues".into())?.dyn_into()?;
    let bytes = Uint8Array::new_with_length(16);
    fill.call1(&crypto, &bytes)?;
    let mut random = [0; 16];
    bytes.copy_to(&mut random);
    Ok(random)
}
