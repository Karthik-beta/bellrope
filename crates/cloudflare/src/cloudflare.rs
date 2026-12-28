//! The Worker's entry: hands each request to the part that answers it.

use crate::{sender_object, telegram_object};
use worker::{event, Context, Env, Request, Response, Result};

#[event(fetch)]
async fn fetch(request: Request, env: Env, _context: Context) -> Result<Response> {
    let path = request.path();
    match path.as_str() {
        "/telegram" => telegram_object::receive(request, &env).await,
        "/invite" | "/people" | "/remove" => telegram_object::from_owner(request, &env).await,
        _ if path.starts_with("/pager/") => sender_object::receive(request, &env).await,
        _ => Response::error("not found", 404),
    }
}
