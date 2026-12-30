use moot_api::{ApiError, Boot, Done, Nothing, ReportFailure};

use super::Cx;
use crate::report;
use crate::{App, Server, VERSION, store, text};

pub async fn boot(app: &App, cx: &Cx, _: Nothing) -> Result<Boot, ApiError> {
    let (me, max_upload) = (cx.caller()?.id, app.max_upload);
    let active_user_ids = app.active();
    // In one transaction: whatever is not in here has a later `seq`, and comes on the stream.
    let boot = app.store.read(move |tx| {
        Ok(Boot {
            me: store::me(tx, me)?,
            workspace: store::workspace(tx)?,
            users: store::users(tx, 0, u32::MAX)?,
            channels: store::channels_of(tx, me)?,
            active_user_ids,
            seq: store::newest_seq(tx)?,
            version: VERSION.into(),
            max_message: text::MAX_MESSAGE as u32,
            max_upload,
        })
    });
    Ok(boot.await?)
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
