//! Connects one alert's Durable Object to Cloudflare: its requests, its storage, its alarm and the parts it calls.
//! `alert.rs` holds what it does.

use crate::alert::{OneAlert, Reply};
use crate::log;
use crate::open_alerts;
use crate::outside::{stored_text, Failure, Listing, Others, Storage, Value};
use crate::plan_file::{self, PlanFile};
use crate::telegram;
use crate::telegram_object;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::time::Duration;
use worker::js_sys::{Array, Number, Object, Reflect};
use worker::wasm_bindgen::JsValue;
use worker::{
    console_log, durable_object, wasm_bindgen, Date, Delay, DurableObject, Env, Error, ListOptions, Method, Request,
    RequestInit, Response, Result, State, Stub,
};

/// The alert's key and what to do, from `/pager/KEY`, `/pager/KEY/resolve` or `/pager/KEY/wake`.
pub fn route(path: &str) -> Option<(&str, &str)> {
    let rest = path.strip_prefix("/pager/")?;
    let (key, wish) = rest.split_once('/').unwrap_or((rest, ""));
    crate::senders::good_id(key).then_some((key, wish))
}

/// Sends a request without a body to another object.
pub async fn post(object: &Stub, path: &str) -> Result<Response> {
    post_text(object, path, "").await // others
}

/// Sends a text to another object.
pub async fn post_text(object: &Stub, path: &str, text: &str) -> Result<Response> {
    let mut init = RequestInit::new();
    init.with_method(Method::Post).with_body(Some(text.into()));
    let request = Request::new_with_init(&format!("https://object{path}"), &init)?;
    object.fetch_with_request(request).await // others
}

/// One alert. Its name is the alert's key.
#[durable_object]
pub struct Pager {
    state: State,
    env: Env,
    /// The last sign of life of the run that sends messages, or zero. A stop forgets it, and the run too.
    alive_ms: Cell<u64>,
}

impl Pager {
    /// The alert's answer to a request. A failure means that nothing was accepted.
    async fn answer(&self, mut request: Request) -> std::result::Result<Reply, Failure> {
        let storage = self.state.storage();
        let path = request.path();
        // Whoever has only the object's ID, from a button, asks for the key first.
        if path == "/key" {
            let key = stored_text(&storage, "key").await?; // storage
            return Ok(key.map_or_else(|| (404, "not found".into()), |key| (200, key)));
        }
        let Some((key, wish)) = route(&path) else {
            return Ok((404, "not found".into()));
        };
        let others = Parts::new(&self.env, key, wish == "wake");
        let mut alert = OneAlert::new(
            &storage,
            &others,
            &self.alive_ms,
            key.into(),
            self.state.id().to_string(),
        );
        match (request.method(), wish) {
            (Method::Get, "") => alert.describe().await, // storage
            (Method::Post, "") => {
                let text = request.text().await?; // others
                alert.receive(text, plan(&self.env)).await // others
            }
            (Method::Post, "resolve") => alert.resolve().await, // others
            (Method::Post, "press") => alert.press(&request.text().await?).await, // others
            (Method::Post, "wake") => alert.woken().await.map(|()| (200, String::new())), // others
            (_, "" | "resolve" | "press" | "wake") => Ok((405, "method not allowed".into())),
            _ => Ok((404, "not found".into())),
        }
    }
}

impl DurableObject for Pager {
    fn new(state: State, env: Env) -> Self {
        Self {
            state,
            env,
            alive_ms: Cell::new(0),
        }
    }

    /// Every failure is logged and answered, so that the sender knows the alert wasn't accepted.
    async fn fetch(&self, request: Request) -> Result<Response> {
        let path = request.path();
        // others
        match self.answer(request).await {
            Ok((200, text)) => Response::ok(text),
            Ok((status, text)) => Response::error(text, status),
            Err(error) => {
                let key = route(&path).map_or("", |(key, _)| key);
                write_log(key, "request failed", &error.to_string());
                Response::error("this alert can't be read or saved, so nothing was accepted", 500)
            }
        }
    }

    async fn alarm(&self) -> Result<Response> {
        let storage = self.state.storage();
        // Without a saved key there is no saved alert either. The name then only helps to read the log.
        let saved = stored_text(&storage, "key").await.ok().flatten(); // storage
        let key = saved.or_else(|| self.state.id().name()).unwrap_or_default();
        let others = Parts::new(&self.env, &key, true);
        let alert = OneAlert::new(
            &storage,
            &others,
            &self.alive_ms,
            key.clone(),
            self.state.id().to_string(),
        );
        alert.alarm().await?; // others
        Response::ok("done")
    }
}

/// The plan that was deployed with this version. The error lists every problem, without any names (PLAN-1).
pub fn plan(env: &Env) -> std::result::Result<PlanFile, String> {
    let text = env.var("PLAN").map_err(|error| error.to_string())?.to_string();
    plan_file::read(&text).map_err(|problems| {
        let problems: Vec<_> = problems.iter().map(ToString::to_string).collect();
        problems.join("; ")
    })
}

/// A stored number, if it is a whole one that JavaScript keeps exactly.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the range is checked first"
)]
pub fn number(value: &JsValue) -> Option<u64> {
    let value = value.as_f64()?;
    let exact = (0.0..=Number::MAX_SAFE_INTEGER).contains(&value) && value.fract() == 0.0;
    exact.then_some(value as u64)
}

/// The other way round. A number that JavaScript can't keep exactly is an error, so nothing is saved wrongly.
#[expect(clippy::cast_precision_loss, reason = "the range is checked")]
pub fn to_store(number: u64) -> Result<JsValue> {
    let value = number as f64;
    if value > Number::MAX_SAFE_INTEGER {
        return Err(Error::RustError(format!("{number} is too big to save")));
    }
    Ok(value.into())
}

fn write_log(key: &str, step: &str, error: &str) {
    console_log!("{}", log::entry(key, "pager", step, error));
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self(error.to_string())
    }
}

impl From<Failure> for Error {
    fn from(Failure(why): Failure) -> Self {
        // A plain message, because Wrangler 4.177.0 crashes on Windows when it prints an error
        // whose stack has a WebAssembly frame.
        Self::JsError(why)
    }
}

/// Reads a stored value.
fn read(value: &JsValue) -> Value {
    if let Some(text) = value.as_string() {
        return Value::Text(text);
    }
    let read = if Array::is_array(value) {
        let numbers: Option<_> = Array::from(value).iter().map(|value| number(&value)).collect();
        numbers.map(Value::Numbers)
    } else {
        number(value).map(Value::Number)
    };
    read.unwrap_or(Value::Unreadable)
}

fn written(value: Value) -> Result<JsValue> {
    match value {
        Value::Number(number) => to_store(number),
        Value::Numbers(numbers) => Ok(numbers.into_iter().map(to_store).collect::<Result<Array>>()?.into()),
        Value::Text(text) => Ok(text.into()),
        Value::Unreadable => Err(Error::RustError("a damaged value can't be saved".into())),
    }
}

impl Storage for worker::Storage {
    fn now_ms(&self) -> u64 {
        Date::now().as_millis()
    }

    async fn get(&self, name: &str) -> std::result::Result<Option<Value>, Failure> {
        let found = self.get_multiple(vec![name]).await?; // storage
        let found = found.get(&name.into());
        Ok((!found.is_undefined()).then(|| read(&found)))
    }

    async fn put(&self, changes: Vec<(String, Value)>) -> std::result::Result<(), Failure> {
        let all = Object::new();
        for (name, value) in changes {
            Reflect::set(&all, &name.into(), &written(value)?).map_err(Error::from)?;
        }
        Ok(self.put_multiple_raw(all).await?) // storage
    }

    async fn delete(&self, name: &str) -> std::result::Result<(), Failure> {
        Self::delete(self, name).await?; // storage
        Ok(())
    }

    async fn delete_all(&self) -> std::result::Result<(), Failure> {
        Ok(Self::delete_all(self).await?) // storage
    }

    async fn list(&self, what: Listing<'_>) -> std::result::Result<Vec<(String, Value)>, Failure> {
        let mut options = ListOptions::new().prefix(what.prefix).reverse(what.reverse);
        if let Some(start) = what.start {
            options = options.start(start);
        }
        if let Some(limit) = what.limit {
            options = options.limit(limit);
        }
        let found = self.list_with_options(options).await?; // storage
        let mut values = Vec::new();
        for entry in found.entries() {
            let entry = Array::from(&entry.map_err(Error::from)?);
            values.push((entry.get(0).as_string().unwrap_or_default(), read(&entry.get(1))));
        }
        Ok(values)
    }

    async fn sync(&self) -> std::result::Result<(), Failure> {
        Ok(Self::sync(self).await?) // others
    }

    async fn get_alarm(&self) -> std::result::Result<Option<u64>, Failure> {
        // storage
        Ok(Self::get_alarm(self).await?.and_then(|set| u64::try_from(set).ok()))
    }

    async fn set_alarm(&self, wait_ms: u64) -> std::result::Result<(), Failure> {
        Ok(Self::set_alarm(self, Duration::from_millis(wait_ms)).await?) // storage
    }
}

/// The parts that an alert calls.
struct Parts<'a> {
    env: &'a Env,
    key: &'a str,
    /// Only for tests: the list of people takes three seconds, so that something else can happen meanwhile (SIM-2).
    slow: bool,
}

impl<'a> Parts<'a> {
    fn new(env: &'a Env, key: &'a str, running: bool) -> Self {
        let slow = cfg!(feature = "test-faults") && running && key.starts_with("slow-people-");
        Self { env, key, slow }
    }
}

impl Others for Parts<'_> {
    async fn people(&self, names: &[String]) -> std::result::Result<BTreeMap<String, i64>, Failure> {
        if self.slow {
            self.log("held back", "");
            Delay::from(Duration::from_secs(3)).await; // others
        }
        Ok(telegram_object::chats(self.env, names).await?) // others
    }

    async fn tell(&self, call: telegram::Call) -> Option<String> {
        telegram_object::tell(self.env, self.key, call).await // others
    }

    async fn tell_list(&self, due_ms: Option<u64>, version: u64) -> std::result::Result<(), Failure> {
        let key = self.key;
        // After a question mark, because a list that still runs the release before reads only the path (FAIL-6).
        let (method, path) = due_ms.map_or((Method::Delete, format!("/{key}/?{version}")), |due_ms| {
            (Method::Put, format!("/{key}/{due_ms}?{version}"))
        });
        let request = Request::new(&format!("https://object{path}"), method)?;
        let reply = open_alerts::list(self.env)?.fetch_with_request(request).await?; // others
        match reply.status_code() {
            200 => Ok(()),
            status => Err(Failure(format!("the list of open alerts answered {status}"))),
        }
    }

    fn log(&self, step: &str, error: &str) {
        write_log(self.key, step, error);
    }
}
