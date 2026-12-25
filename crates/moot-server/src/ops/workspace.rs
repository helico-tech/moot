use moot_api::{ApiError, EventBody, UpdateWorkspace, Workspace};

use super::Cx;
use crate::store::{self, Sent};
use crate::{App, text};

pub async fn update(app: &App, _: &Cx, input: UpdateWorkspace) -> Result<Workspace, ApiError> {
    let name = text::name(&input.name).map_err(|e| e.at("name"))?;
    let workspace = app.store.write(move |tx, out| {
        let before = store::workspace(tx)?;
        if before.name == name {
            return Ok(before);
        }
        store::rename_workspace(tx, &name)?;
        let workspace = Workspace { name, ..before };
        out.events.push(Sent::to_everyone(EventBody::WorkspaceUpdated { workspace: workspace.clone() }));
        Ok(workspace)
    });
    Ok(workspace.await?)
}
