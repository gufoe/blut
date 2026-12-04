//! BlueZ pairing agent: forwards PIN/passkey/confirmation requests to the UI.

use super::worker::Ctx;
use bluer::agent::{Agent, ReqError, ReqResult};
use std::future::Future;
use std::pin::Pin;

type Handler<Req, Res> =
    Box<dyn Fn(Req) -> Pin<Box<dyn Future<Output = ReqResult<Res>> + Send>> + Send + Sync>;

/// Wrap an async closure taking the context into a bluer agent callback.
fn handler<Req, Res, F, Fut>(ctx: &Ctx, f: F) -> Option<Handler<Req, Res>>
where
    Req: Send + 'static,
    F: Fn(Ctx, Req) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = ReqResult<Res>> + Send + 'static,
{
    let ctx = ctx.clone();
    Some(Box::new(move |req| Box::pin(f(ctx.clone(), req))))
}

fn accepted(answer: Option<String>) -> ReqResult<()> {
    answer.map(|_| ()).ok_or(ReqError::Rejected)
}

pub fn make(ctx: &Ctx) -> Agent {
    Agent {
        request_default: true,
        request_pin_code: handler(ctx, |ctx, req: bluer::agent::RequestPinCode| async move {
            let msg = format!("Enter the PIN for {}", req.device);
            ctx.ask(req.device, "PIN required", msg, true)
                .await
                .filter(|s| !s.is_empty())
                .ok_or(ReqError::Rejected)
        }),
        request_passkey: handler(ctx, |ctx, req: bluer::agent::RequestPasskey| async move {
            let msg = format!("Enter the 6-digit passkey for {}", req.device);
            ctx.ask(req.device, "Passkey required", msg, true)
                .await
                .and_then(|s| s.trim().parse::<u32>().ok())
                .ok_or(ReqError::Rejected)
        }),
        display_pin_code: handler(ctx, |ctx, req: bluer::agent::DisplayPinCode| async move {
            ctx.toast(format!("Type PIN {} on {} then press Enter", req.pincode, req.device), false);
            Ok(())
        }),
        display_passkey: handler(ctx, |ctx, req: bluer::agent::DisplayPasskey| async move {
            if req.entered == 0 {
                ctx.toast(format!("Type {:06} on {} then press Enter", req.passkey, req.device), false);
            }
            Ok(())
        }),
        request_confirmation: handler(ctx, |ctx, req: bluer::agent::RequestConfirmation| async move {
            let msg = format!("Does {} show the passkey {:06}?", req.device, req.passkey);
            accepted(ctx.ask(req.device, "Confirm pairing", msg, false).await)
        }),
        request_authorization: handler(ctx, |ctx, req: bluer::agent::RequestAuthorization| async move {
            let msg = format!("{} wants to pair with this computer. Allow?", req.device);
            accepted(ctx.ask(req.device, "Pairing request", msg, false).await)
        }),
        // Services of already-paired devices are allowed (same as blueman).
        authorize_service: handler(ctx, |_, _: bluer::agent::AuthorizeService| async { Ok(()) }),
        ..Default::default()
    }
}
