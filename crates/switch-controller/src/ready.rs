/*
 * SPDX-FileCopyrightText: Copyright (c) 2026 NVIDIA CORPORATION & AFFILIATES. All rights reserved.
 * SPDX-License-Identifier: Apache-2.0
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 * http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

//! Handler for SwitchControllerState::Ready.

use carbide_uuid::switch::SwitchId;
use component_manager::component_common::{PowerStatePollOutcome, interpret_power_state_poll};
use db::switch as db_switch;
use model::switch::{ReProvisioningState, Switch, SwitchControllerState, SwitchStatus};
use sqlx::PgTransaction;
use state_controller::state_handler::{
    StateHandlerContext, StateHandlerError, StateHandlerOutcome,
};

use crate::context::SwitchStateHandlerContextObjects;
use crate::maintenance::build_switch_endpoint;

/// Handles the Ready state for a switch.
///
/// If the switch is marked for deletion, transitions to `Deleting`.
/// If a maintenance request has been posted via `switch_maintenance_requested`,
/// transitions to `Maintenance` with the requested operation. If rack-level
/// reprovisioning has been requested, transitions to `ReProvisioning`.
/// Otherwise polls the configured component manager backend for the current
/// power state (best-effort observation) and idles.
pub async fn handle_ready(
    switch_id: &SwitchId,
    state: &mut Switch,
    ctx: &mut StateHandlerContext<'_, SwitchStateHandlerContextObjects>,
) -> Result<StateHandlerOutcome<SwitchControllerState>, StateHandlerError> {
    if state.is_marked_as_deleted() {
        return Ok(StateHandlerOutcome::transition(
            SwitchControllerState::Deleting,
        ));
    }

    if let Some(req) = state.switch_maintenance_requested.as_ref() {
        tracing::info!(
            operation = ?req.operation,
            initiator = %req.initiator,
            "Switch maintenance requested; transitioning to Maintenance"
        );
        return Ok(StateHandlerOutcome::transition(
            SwitchControllerState::Maintenance {
                operation: req.operation,
            },
        ));
    }

    if let Some(req) = &state.switch_reprovisioning_requested {
        if req.initiator.starts_with("rack-") {
            tracing::info!(
                "Rack-level firmware upgrade requested — transitioning to WaitingForRackFirmwareUpgrade"
            );
            return Ok(StateHandlerOutcome::transition(
                SwitchControllerState::ReProvisioning {
                    reprovisioning_state: ReProvisioningState::WaitingForRackFirmwareUpgrade,
                },
            ));
        }

        tracing::warn!(
            "unknown initiator for switch reprovisioning request: {}",
            req.initiator
        );
        return Ok(StateHandlerOutcome::transition(
            SwitchControllerState::Error {
                cause: format!(
                    "unknown initiator for switch reprovisioning request: {}",
                    req.initiator
                ),
            },
        ));
    }

    let txn = poll_power_state(switch_id, state, ctx).await;

    Ok(StateHandlerOutcome::do_nothing().with_txn_opt(txn))
}

/// On a successful response, the observed `pstate` for this switch is
/// persisted to the `switches.status` column and the in-memory `state`
/// is updated to match.
async fn poll_power_state(
    switch_id: &SwitchId,
    state: &mut Switch,
    ctx: &mut StateHandlerContext<'_, SwitchStateHandlerContextObjects>,
) -> Option<PgTransaction<'static>> {
    let Some(component_manager) = ctx.services.component_manager.as_ref() else {
        tracing::debug!(
            switch_id = %switch_id,
            "Switch Ready: skipping power state poll; component manager not configured",
        );
        return None;
    };

    let Some(rack_id) = state.rack_id.as_ref() else {
        tracing::debug!(
            switch_id = %switch_id,
            "Switch Ready: skipping power state poll; switch has no rack association",
        );
        return None;
    };

    let endpoint = match build_switch_endpoint(
        switch_id,
        state,
        &ctx.services.db_pool,
        ctx.services.credential_manager.as_ref(),
    )
    .await
    {
        Ok(endpoint) => endpoint,
        Err(cause) => {
            tracing::debug!(
                switch_id = %switch_id,
                rack_id = %rack_id,
                cause = %cause,
                "Switch Ready: skipping power state poll; unable to build endpoint",
            );
            return None;
        }
    };

    let rack_id_str = rack_id.to_string();
    let results = match component_manager
        .nv_switch
        .get_power_state(std::slice::from_ref(&endpoint))
        .await
    {
        Ok(results) => results,
        Err(error) => {
            tracing::warn!(
                switch_id = %switch_id,
                rack_id = %rack_id_str,
                backend = component_manager.nv_switch.name(),
                error = %error,
                "Switch get power state transport error",
            );
            return None;
        }
    };

    match interpret_power_state_poll(results) {
        PowerStatePollOutcome::Observed(observed_power_state) => {
            tracing::info!(
                switch_id = %switch_id,
                rack_id = %rack_id_str,
                backend = component_manager.nv_switch.name(),
                power_state = %observed_power_state,
                "Switch get power state succeeded",
            );
            persist_observed_power_state(switch_id, state, ctx, &observed_power_state).await
        }
        PowerStatePollOutcome::BackendError(error) => {
            tracing::warn!(
                switch_id = %switch_id,
                rack_id = %rack_id_str,
                backend = component_manager.nv_switch.name(),
                error = %error,
                "Switch get power state returned an error result",
            );
            None
        }
        PowerStatePollOutcome::NoPowerState => {
            tracing::debug!(
                switch_id = %switch_id,
                backend = component_manager.nv_switch.name(),
                "Switch get power state did not return a power state",
            );
            None
        }
        PowerStatePollOutcome::NoResult => {
            tracing::debug!(
                switch_id = %switch_id,
                backend = component_manager.nv_switch.name(),
                "Switch get power state returned no result",
            );
            None
        }
    }
}

async fn persist_observed_power_state(
    switch_id: &SwitchId,
    state: &mut Switch,
    ctx: &mut StateHandlerContext<'_, SwitchStateHandlerContextObjects>,
    observed_power_state: &str,
) -> Option<PgTransaction<'static>> {
    let new_status = match state.status.as_ref() {
        Some(existing) => SwitchStatus {
            switch_name: existing.switch_name.clone(),
            power_state: observed_power_state.to_owned(),
            health_status: existing.health_status.clone(),
        },
        None => SwitchStatus {
            switch_name: state.config.name.clone(),
            power_state: observed_power_state.to_owned(),
            health_status: String::new(),
        },
    };

    if state
        .status
        .as_ref()
        .is_some_and(|s| s.power_state == new_status.power_state)
    {
        tracing::debug!(
            switch_id = %switch_id,
            power_state = %new_status.power_state,
            "Switch status power_state unchanged; skipping DB write",
        );
        return None;
    }

    let previous_status = state.status.replace(new_status);

    let mut txn = match ctx.services.db_pool.begin().await {
        Ok(txn) => txn,
        Err(error) => {
            state.status = previous_status;
            tracing::warn!(
                switch_id = %switch_id,
                error = %error,
                "Switch Ready: failed to begin txn while persisting observed power state",
            );
            return None;
        }
    };

    if let Err(error) = db_switch::update(state, &mut txn).await {
        state.status = previous_status;
        tracing::warn!(
            switch_id = %switch_id,
            error = %error,
            "Switch Ready: failed to persist observed power state to DB",
        );
        return None;
    }

    tracing::info!(
        switch_id = %switch_id,
        power_state = %observed_power_state,
        "Switch Ready: persisted observed power state",
    );

    Some(txn)
}
