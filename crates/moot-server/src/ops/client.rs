use moot_api::{ApiError, Boot, Done, Nothing, ReportFailure};

use super::Cx;
use crate::{App, Server, membership, report};

pub async fn boot(app: &App, cx: &Cx, _: Nothing) -> Result<Boot, ApiError> {
    let (me, max_upload) = (cx.caller()?.id, app.upload_limit());
    let active_user_ids = app.active();
    Ok(app.store.read(move |tx| membership::boot(tx, me, active_user_ids, max_upload)).await?)
}

pub async fn report(server: &Server, cx: &Cx, input: ReportFailure) -> Result<Done, ApiError> {
    let me = cx.account()?;
    let failure = report::checked(me, input, server.asset)?;
    if server.limits {
        server.buckets.check_report(me.id, &server.clock)?;
    }
    failure.log();
    Ok(Done {})
}
