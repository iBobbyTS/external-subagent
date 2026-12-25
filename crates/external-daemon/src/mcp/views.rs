//! Read-only public projections of the daemon RPC views.
//!
//! Extracted mechanically from the former private `mcp::server` module; the
//! facade at `crate::mcp` keeps every historical path importable.
use super::errors::{protocol_error, ToolError};
use super::schemas::StatusInput;
use super::types::{
    public_task_id, PublicDecision, PublicPendingRequest, PublicResponseDisposition,
};
use crate::observation::OBSERVATION_SCHEMA;
use crate::rpc::{
    AgentCapabilitiesView, AgentEffortSelectionModeView, AgentModelSelectionModeView,
    AgentPermissionModeView, AgentScopeStatusView, AgentStatusView, CapabilityMaturityView,
    ComponentStateView, SystemStatusView, TaskActivityView, TaskHeaderView, TaskObservationView,
    TaskResultView, TaskView, TelemetryStatusView,
};
use external_store::TaskOutcome;
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PublicComponentState {
    Ready,
    Degraded,
    Unavailable,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PublicCapabilityMaturity {
    BetaReady,
    ExperimentalUnverifiedRuntime,
}

impl From<CapabilityMaturityView> for PublicCapabilityMaturity {
    fn from(value: CapabilityMaturityView) -> Self {
        match value {
            CapabilityMaturityView::BetaReady => Self::BetaReady,
            CapabilityMaturityView::ExperimentalUnverifiedRuntime => {
                Self::ExperimentalUnverifiedRuntime
            }
        }
    }
}

impl From<ComponentStateView> for PublicComponentState {
    fn from(value: ComponentStateView) -> Self {
        match value {
            ComponentStateView::Ready => Self::Ready,
            ComponentStateView::Degraded => Self::Degraded,
            ComponentStateView::Unavailable => Self::Unavailable,
            ComponentStateView::Unknown => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PublicAgentCapabilities {
    pub max_rpc_request_frame_bytes: usize,
    pub max_rpc_response_frame_bytes: usize,
    pub max_wait_ms: u64,
    pub maturity: BTreeMap<String, PublicCapabilityMaturity>,
    pub observation: PublicObservationCapability,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PublicObservationCapability {
    pub public_reasoning_default: bool,
    pub defaults: PublicObservationDefaults,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PublicObservationDefaults {
    pub top_tools: usize,
    pub recent_calls_per_tool: usize,
    pub reasoning_chars: usize,
}

impl From<AgentCapabilitiesView> for PublicAgentCapabilities {
    fn from(value: AgentCapabilitiesView) -> Self {
        let maturity = value
            .maturity
            .into_iter()
            .map(|(name, maturity)| (name, maturity.into()))
            .collect();
        Self {
            max_rpc_request_frame_bytes: value.max_rpc_request_frame_bytes,
            max_rpc_response_frame_bytes: value.max_rpc_response_frame_bytes,
            max_wait_ms: value.max_wait_ms,
            maturity,
            observation: PublicObservationCapability {
                public_reasoning_default: value.observation.public_reasoning_default,
                defaults: PublicObservationDefaults {
                    top_tools: value.observation.defaults.top_tools,
                    recent_calls_per_tool: value.observation.defaults.recent_calls_per_tool,
                    reasoning_chars: value.observation.defaults.reasoning_chars,
                },
            },
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentObserveOutput {
    pub tools: Vec<PublicObservedTool>,
    pub reasoning: Option<PublicObservedReasoning>,
    pub coverage: PublicObservationCoverage,
}

impl JsonSchema for AgentObserveOutput {
    fn schema_name() -> Cow<'static, str> {
        // Display name only: the serialized observation envelope is the
        // neutral `external-subagent-observation/1.1` wire identifier
        // (see docs/mcp-api.md).
        "external-subagent suspicion-only observation".into()
    }

    fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
        let mut value: serde_json::Value =
            serde_json::from_str(include_str!("../../../../schema/observation.schema.json"))
                .expect("packaged observation schema must be valid JSON");
        value
            .as_object_mut()
            .expect("packaged observation schema must be an object")
            .remove("$schema");
        value
            .try_into()
            .expect("packaged observation schema must be a JSON Schema object")
    }
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PublicObservedTool {
    #[schemars(length(min = 1))]
    pub tool_name: String,
    #[schemars(range(min = 1))]
    pub call_count: u64,
    #[schemars(length(min = 1, max = 5))]
    pub recent_calls: Vec<PublicObservedCall>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PublicObservedCallStatus {
    /// No native phase evidence was observed for this call.
    Unknown,
    Pending,
    Running,
    /// The native source proved the call ended without success/failure evidence.
    Finished,
    /// The native source supplied explicit success evidence.
    Succeeded,
    Failed,
    Cancelled,
}

impl From<crate::observation::ObservedCallStatus> for PublicObservedCallStatus {
    fn from(value: crate::observation::ObservedCallStatus) -> Self {
        use crate::observation::ObservedCallStatus;
        match value {
            ObservedCallStatus::Unknown => Self::Unknown,
            ObservedCallStatus::Pending => Self::Pending,
            ObservedCallStatus::Running => Self::Running,
            ObservedCallStatus::Finished => Self::Finished,
            ObservedCallStatus::Succeeded => Self::Succeeded,
            ObservedCallStatus::Failed => Self::Failed,
            ObservedCallStatus::Cancelled => Self::Cancelled,
        }
    }
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PublicObservedCall {
    #[schemars(range(min = 1))]
    pub seq: u64,
    #[schemars(length(min = 1))]
    pub tool_call_id: String,
    pub arguments: serde_json::Map<String, serde_json::Value>,
    pub arguments_truncated: bool,
    pub redacted_fields: u64,
    /// Phase/outcome evidence from the native source; `unknown` means no
    /// phase fact was observed, `finished` means ended without success/failure
    /// evidence, and `succeeded` only comes from an explicit native fact.
    pub status: PublicObservedCallStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PublicSourceProtocol {
    CodexAppServer,
    ZcodeSession,
    ZcodeTelemetryV4,
    DshAcpV1,
    AgyStreamJson,
    Runtime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PublicReasoningChannel {
    Summary,
    Thought,
}

/// The native protocol/channel that produced the exposed public reasoning.
/// This is observation evidence, not a per-adapter capability promise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PublicReasoningSource {
    pub protocol: PublicSourceProtocol,
    pub channel: PublicReasoningChannel,
}

impl From<external_contract::events::SourceProtocol> for PublicSourceProtocol {
    fn from(value: external_contract::events::SourceProtocol) -> Self {
        use external_contract::events::SourceProtocol;
        match value {
            SourceProtocol::CodexAppServer => Self::CodexAppServer,
            SourceProtocol::ZcodeSession => Self::ZcodeSession,
            SourceProtocol::ZcodeTelemetryV4 => Self::ZcodeTelemetryV4,
            SourceProtocol::DshAcpV1 => Self::DshAcpV1,
            SourceProtocol::AgyStreamJson => Self::AgyStreamJson,
            SourceProtocol::Runtime => Self::Runtime,
        }
    }
}

impl From<crate::observation::PublicReasoningSource> for PublicReasoningSource {
    fn from(value: crate::observation::PublicReasoningSource) -> Self {
        use external_contract::events::PublicReasoningChannel as Channel;
        Self {
            protocol: value.protocol.into(),
            channel: match value.channel {
                Channel::Summary => PublicReasoningChannel::Summary,
                Channel::Thought => PublicReasoningChannel::Thought,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PublicObservedReasoning {
    #[schemars(length(max = 200))]
    pub text: String,
    pub truncated: bool,
    /// Present only when a public reasoning delta was actually observed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<PublicReasoningSource>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PublicObservationCoverage {
    pub tool_history_complete: bool,
    pub reasoning_complete: bool,
    pub dropped_events: u64,
}

impl TryFrom<TaskObservationView> for AgentObserveOutput {
    type Error = ToolError;

    fn try_from(value: TaskObservationView) -> Result<Self, Self::Error> {
        if value.schema != OBSERVATION_SCHEMA
            || value.count_scope != "agent_lifetime"
            || value
                .reasoning
                .as_ref()
                .is_some_and(|reasoning| reasoning.text.chars().count() > 200)
            || (value.reasoning.is_none() && value.coverage.reasoning_complete)
        {
            return Err(protocol_error());
        }
        Ok(Self {
            tools: value
                .tools
                .into_iter()
                .map(|tool| PublicObservedTool {
                    tool_name: tool.tool_name,
                    call_count: tool.call_count,
                    recent_calls: tool
                        .recent_calls
                        .into_iter()
                        .map(|call| PublicObservedCall {
                            seq: call.seq,
                            tool_call_id: call.tool_call_id,
                            arguments: call.arguments,
                            arguments_truncated: call.arguments_truncated,
                            redacted_fields: call.redacted_fields,
                            status: call.status.into(),
                        })
                        .collect(),
                })
                .collect(),
            reasoning: value.reasoning.map(|reasoning| PublicObservedReasoning {
                text: reasoning.text,
                truncated: reasoning.truncated,
                source: reasoning.source.map(Into::into),
            }),
            coverage: PublicObservationCoverage {
                tool_history_complete: value.coverage.tool_history_complete,
                reasoning_complete: value.coverage.reasoning_complete,
                dropped_events: value.coverage.dropped_events,
            },
        })
    }
}

/// Model-facing status keeps route/capability/readiness only. Deployment
/// identity, config revisions, adapter transport detail and per-scope
/// probe evidence stay on the daemon RPC view, where the CLI diagnose
/// owner reads them.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct SystemStatusOutput {
    pub mcp_version: String,
    pub components: BTreeMap<String, PublicComponentState>,
    pub capabilities: PublicAgentCapabilities,
    #[serde(rename = "subagents")]
    pub agents: Vec<PublicAgentStatus>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PublicAgentStatus {
    #[serde(rename = "subagent")]
    pub agent: String,
    pub configured: bool,
    pub enabled: bool,
    pub spawn_supported: bool,
    /// Present only when the expected and observed versions are both known and
    /// differ; `instruction` is the byte-exact advisory.
    pub version_mismatch: Option<PublicVersionMismatch>,
    pub permission_modes: Vec<PublicAgentPermissionMode>,
    pub model_selection: PublicAgentModelSelectionCapability,
    pub effort_selection: PublicEffortSelectionCapability,
    /// Present only when model-catalog discovery has ever recorded evidence
    /// for this subagent (`status(probe=true)` or an explicit models call).
    /// Never discovered → absent, never an empty placeholder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub models: Option<PublicAgentModelsStatus>,
    pub local: PublicAgentScopeStatus,
    pub auth: PublicAgentScopeStatus,
    pub hi: PublicAgentScopeStatus,
}

/// The public projection of recorded model-catalog evidence: picker tokens
/// usable in spawn `model`, the evidence source label, and a bounded reason
/// when discovery degraded (for example `stale_config_revision`,
/// `auth_required`, or `model_catalog_empty`).
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PublicAgentModelsStatus {
    pub supported: bool,
    pub tokens: Vec<String>,
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub checked_at_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PublicVersionMismatch {
    pub expected: String,
    pub observed: String,
    pub instruction: String,
}

#[derive(Debug, Clone, Copy, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PublicAgentPermissionMode {
    Build,
    Edit,
    Plan,
    Yolo,
}

#[derive(Debug, Clone, Copy, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PublicAgentModelSelectionMode {
    NativeOnly,
    CatalogToken,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PublicAgentModelSelectionCapability {
    pub supported: bool,
    pub mode: PublicAgentModelSelectionMode,
}

#[derive(Debug, Clone, Copy, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PublicEffortSelectionMode {
    ClosedSet,
    PassthroughToken,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PublicEffortSelectionCapability {
    pub supported: bool,
    pub mode: PublicEffortSelectionMode,
}

impl From<AgentPermissionModeView> for PublicAgentPermissionMode {
    fn from(value: AgentPermissionModeView) -> Self {
        match value {
            AgentPermissionModeView::Build => Self::Build,
            AgentPermissionModeView::Edit => Self::Edit,
            AgentPermissionModeView::Plan => Self::Plan,
            AgentPermissionModeView::Yolo => Self::Yolo,
        }
    }
}

impl From<AgentModelSelectionModeView> for PublicAgentModelSelectionMode {
    fn from(value: AgentModelSelectionModeView) -> Self {
        match value {
            AgentModelSelectionModeView::NativeOnly => Self::NativeOnly,
            AgentModelSelectionModeView::CatalogToken => Self::CatalogToken,
        }
    }
}

impl From<AgentEffortSelectionModeView> for PublicEffortSelectionMode {
    fn from(value: AgentEffortSelectionModeView) -> Self {
        match value {
            AgentEffortSelectionModeView::ClosedSet => Self::ClosedSet,
            AgentEffortSelectionModeView::PassthroughToken => Self::PassthroughToken,
        }
    }
}

/// Readiness conclusion only. The probe evidence behind it (scope paths,
/// version, checked_at_ms, reason) stays on the RPC view for CLI diagnose.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PublicAgentScopeStatus {
    pub state: PublicComponentState,
}

impl From<AgentScopeStatusView> for PublicAgentScopeStatus {
    fn from(value: AgentScopeStatusView) -> Self {
        Self {
            state: value.state.into(),
        }
    }
}

impl From<AgentStatusView> for PublicAgentStatus {
    fn from(value: AgentStatusView) -> Self {
        Self {
            agent: value.agent,
            configured: value.configured,
            enabled: value.enabled,
            spawn_supported: value.spawn_supported,
            version_mismatch: value.version_mismatch.map(|mismatch| PublicVersionMismatch {
                expected: mismatch.expected,
                observed: mismatch.observed,
                instruction: mismatch.instruction,
            }),
            permission_modes: value.permission_modes.into_iter().map(Into::into).collect(),
            model_selection: PublicAgentModelSelectionCapability {
                supported: value.model_selection.supported,
                mode: value.model_selection.mode.into(),
            },
            effort_selection: PublicEffortSelectionCapability {
                supported: value.effort_selection.supported,
                mode: value.effort_selection.mode.into(),
            },
            models: value.models.map(|models| PublicAgentModelsStatus {
                supported: models.supported,
                tokens: models.tokens,
                source: models.source,
                version: models.version,
                checked_at_ms: models.checked_at_ms,
                reason: models.reason,
            }),
            local: value.local.into(),
            auth: value.auth.into(),
            hi: value.hi.into(),
        }
    }
}

impl SystemStatusOutput {
    pub(super) fn from_view(value: SystemStatusView) -> Self {
        Self {
            mcp_version: value.mcp_version,
            components: value
                .components
                .into_iter()
                .map(|(name, state)| {
                    // The daemon cannot observe the on-demand facade process,
                    // so its daemon view reports Unknown. This projection runs
                    // inside the forwarding facade: a status response the host
                    // can read proves that facade is alive, and this is the
                    // only place that can honestly claim it.
                    if name == "facade" {
                        (name, PublicComponentState::Ready)
                    } else {
                        (name, state.into())
                    }
                })
                .collect(),
            capabilities: value.capabilities.into(),
            agents: value.agents.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct AgentSpawnOutput {
    #[schemars(range(min = 10000000, max = 99999999))]
    pub agent_id: u64,
    pub status: String,
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PublicTask {
    #[schemars(range(min = 10000000, max = 99999999))]
    pub agent_id: u64,
    pub status: String,
    pub session_id: Option<String>,
    pub input_identity: PublicInputIdentity,
}

/// Shared lifecycle projection for wait, cancel and close.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PublicTaskHeader {
    #[schemars(range(min = 10000000, max = 99999999))]
    pub agent_id: u64,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct PublicInputIdentity {
    pub subagent: Option<String>,
    pub config_revision: Option<u64>,
    pub adapter_version: Option<String>,
    pub model: Option<String>,
    pub model_source: Option<String>,
    pub effort: Option<String>,
    pub workspace_path: Option<String>,
    pub permission_mode: Option<String>,
}

impl TryFrom<TaskHeaderView> for PublicTaskHeader {
    type Error = ToolError;

    fn try_from(value: TaskHeaderView) -> Result<Self, Self::Error> {
        Ok(Self {
            agent_id: public_task_id(&value.agent_id)?,
            status: value.status,
        })
    }
}

impl TryFrom<TaskView> for PublicTaskHeader {
    type Error = ToolError;

    fn try_from(value: TaskView) -> Result<Self, Self::Error> {
        Ok(Self {
            agent_id: public_task_id(&value.agent_id)?,
            status: value.status,
        })
    }
}

impl TryFrom<crate::rpc::TaskWaitBody> for AgentWaitOutput {
    type Error = ToolError;

    fn try_from(value: crate::rpc::TaskWaitBody) -> Result<Self, Self::Error> {
        let clean_success = value.result.as_ref().is_some_and(|result| {
            result.outcome == TaskOutcome::Completed
                && !result.partial
                && result.reason_code.is_none()
                && result.failure_message.is_none()
        }) && value.activity.telemetry_status == TelemetryStatusView::Healthy
            && value.activity.diagnostics.is_empty()
            && !value.activity.diagnostics_truncated
            && value
                .activity
                .model_activity
                .as_ref()
                .is_none_or(|model| model.phase == crate::rpc::ModelPhaseView::Completed);
        Ok(Self {
            task: value.task.try_into()?,
            pending_requests: value
                .pending_requests
                .into_iter()
                .map(Into::into)
                .collect(),
            activity: (!clean_success).then(|| value.activity.into()),
            result: value.result.map(TryInto::try_into).transpose()?,
            timed_out: value.timed_out,
            message_receipt: value.message_receipt.map(|r| PublicMessageReceipt {
                message_id: r.message_id,
                state: r.state,
                failure_code: r.failure_code,
            }),
        })
    }
}

impl TryFrom<TaskView> for PublicTask {
    type Error = ToolError;

    fn try_from(value: TaskView) -> Result<Self, Self::Error> {
        Ok(Self {
            agent_id: public_task_id(&value.agent_id)?,
            status: value.status,
            session_id: value.session_id,
            input_identity: PublicInputIdentity {
                subagent: value.input_identity.subagent,
                config_revision: value.input_identity.config_revision,
                adapter_version: value.input_identity.adapter_version,
                model: value.input_identity.model,
                model_source: value.input_identity.model_source,
                effort: value.input_identity.effort,
                workspace_path: value.input_identity.workspace_path,
                permission_mode: value.input_identity.permission_mode,
            },
        })
    }
}

#[derive(Debug, Clone, Copy, Serialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PublicOutcome {
    Completed,
    Failed,
    Cancelled,
    TimedOut,
    RuntimeLost,
    ResultInvalid,
}

impl From<TaskOutcome> for PublicOutcome {
    fn from(value: TaskOutcome) -> Self {
        match value {
            TaskOutcome::Completed => Self::Completed,
            TaskOutcome::Failed => Self::Failed,
            TaskOutcome::Cancelled => Self::Cancelled,
            TaskOutcome::TimedOut => Self::TimedOut,
            TaskOutcome::RuntimeLost => Self::RuntimeLost,
            TaskOutcome::ResultInvalid => Self::ResultInvalid,
        }
    }
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PublicResult {
    pub outcome: PublicOutcome,
    pub final_text: String,
    pub partial: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_bytes: Option<usize>,
    /// `None` marks the last page: the caller has the whole final text.
    pub next_offset: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_message: Option<String>,
}

impl TryFrom<TaskResultView> for PublicResult {
    type Error = ToolError;

    fn try_from(value: TaskResultView) -> Result<Self, Self::Error> {
        let paged = value.offset != 0 || value.next_offset.is_some();
        Ok(Self {
            outcome: value.outcome.into(),
            final_text: value.final_text,
            partial: value.partial,
            offset: paged.then_some(value.offset),
            total_bytes: paged.then_some(value.total_bytes),
            next_offset: value.next_offset,
            reason_code: value.reason_code,
            failure_message: value.failure_message,
        })
    }
}

#[derive(Debug, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct ListedTask {
    #[schemars(range(min = 10000000, max = 99999999))]
    pub agent_id: u64,
    pub status: String,
    pub subagent: Option<String>,
}

impl TryFrom<TaskView> for ListedTask {
    type Error = ToolError;

    fn try_from(value: TaskView) -> Result<Self, Self::Error> {
        Ok(Self {
            agent_id: public_task_id(&value.agent_id)?,
            status: value.status,
            subagent: value.input_identity.subagent,
        })
    }
}

#[derive(Debug, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct AgentListOutput {
    pub tasks: Vec<ListedTask>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PublicTelemetryStatus {
    Healthy,
    Degraded,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PublicModelPhase {
    Started,
    Completed,
    Failed,
    RetryScheduled,
    StreamStalled,
}

/// Native retry information is descriptive only. `will_retry` is not
/// permission for ES or the caller to retry; every field is optional and
/// absent when the native source did not provide it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PublicNativeRetry {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub will_retry: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attempt: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_attempts: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_attempt: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delay_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reset_at: Option<String>,
}

/// The latest native model-activity fact for the current launch. Present only
/// when the native source actually provided one; no wait age or attempt number
/// is invented when the source has no model-activity capability.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PublicModelActivity {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    pub phase: PublicModelPhase,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry: Option<PublicNativeRetry>,
}

impl From<crate::rpc::ModelActivityView> for PublicModelActivity {
    fn from(value: crate::rpc::ModelActivityView) -> Self {
        use crate::rpc::ModelPhaseView;
        let retry = value.retry.map(|retry| PublicNativeRetry {
            will_retry: retry.will_retry,
            retryable: retry.retryable,
            attempt: retry.attempt,
            max_attempts: retry.max_attempts,
            next_attempt: retry.next_attempt,
            delay_ms: retry.delay_ms,
            reset_at: retry.reset_at,
        });
        Self {
            request_id: value.request_id,
            phase: match value.phase {
                ModelPhaseView::Started => PublicModelPhase::Started,
                ModelPhaseView::Completed => PublicModelPhase::Completed,
                ModelPhaseView::Failed => PublicModelPhase::Failed,
                ModelPhaseView::RetryScheduled => PublicModelPhase::RetryScheduled,
                ModelPhaseView::StreamStalled => PublicModelPhase::StreamStalled,
            },
            retry,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PublicCoverageDimension {
    Text,
    Tools,
    PublicReasoning,
    ModelActivity,
    Input,
    Turn,
}

/// A known affected dimension list, or an explicitly unknown scope. Unknown
/// never asserts loss in any specific dimension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(tag = "scope", content = "dimensions", rename_all = "snake_case")]
pub enum PublicDiagnosticImpact {
    Unknown,
    Known(Vec<PublicCoverageDimension>),
}

impl From<external_contract::events::Impact> for PublicDiagnosticImpact {
    fn from(value: external_contract::events::Impact) -> Self {
        use external_contract::events::{CoverageDimension, Impact};
        match value {
            Impact::Unknown => Self::Unknown,
            Impact::Known(dimensions) => Self::Known(
                dimensions
                    .into_iter()
                    .map(|dimension| match dimension {
                        CoverageDimension::Text => PublicCoverageDimension::Text,
                        CoverageDimension::Tools => PublicCoverageDimension::Tools,
                        CoverageDimension::PublicReasoning => {
                            PublicCoverageDimension::PublicReasoning
                        }
                        CoverageDimension::ModelActivity => {
                            PublicCoverageDimension::ModelActivity
                        }
                        CoverageDimension::Input => PublicCoverageDimension::Input,
                        CoverageDimension::Turn => PublicCoverageDimension::Turn,
                    })
                    .collect(),
            ),
        }
    }
}

/// One bounded, already-sanitized diagnostic summary entry. `reason` is the
/// closed common-state disposition vocabulary, `discriminator` a safe native
/// method/type token (never a payload), and `count` counts deduplicated native
/// inputs rather than derived facts or query repetition.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PublicActivityDiagnostic {
    pub source: PublicSourceProtocol,
    pub reason: String,
    pub impact: PublicDiagnosticImpact,
    pub discriminator: String,
    #[schemars(range(min = 1))]
    pub count: u64,
    /// Epoch milliseconds when this reason was last observed.
    pub last_observed_at: u64,
}

impl From<crate::rpc::ActivityDiagnosticView> for PublicActivityDiagnostic {
    fn from(value: crate::rpc::ActivityDiagnosticView) -> Self {
        Self {
            source: value.source.into(),
            reason: value.reason,
            impact: value.impact.into(),
            discriminator: value.discriminator,
            count: value.count,
            last_observed_at: value.last_observed_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PublicActivity {
    pub latest_text_tail: String,
    pub latest_text_truncated: bool,
    /// Tool calls started in the last 60 seconds, across all tools.
    pub tool_calls_last_60s: u64,
    /// Number of tracked in-flight tool calls (scheduled or started without a
    /// matching result/error/permission resolution); 0 when there is no
    /// snapshot or the source has no per-call lifecycle capability.
    pub in_flight_tool_count: u64,
    /// Age in milliseconds of the oldest tracked in-flight tool call, measured
    /// from its first insertion; null when nothing is in flight.
    pub oldest_in_flight_tool_age_ms: Option<u64>,
    pub last_activity_age_ms: Option<u64>,
    pub model_request_active: bool,
    /// Absent unless the native source provided a model-activity fact.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_activity: Option<PublicModelActivity>,
    /// Bounded, deduplicated anomaly explanation behind `telemetry_status`.
    /// Empty means no known anomaly, never that observation is complete.
    /// Optional in the declared schema so a legacy daemon frame that predates
    /// this field still validates; this daemon always serializes it.
    #[serde(default)]
    pub diagnostics: Vec<PublicActivityDiagnostic>,
    /// True when entries beyond the bounded cap were folded into a
    /// `summary_limit` record. Optional in the schema for legacy frames only.
    #[serde(default)]
    pub diagnostics_truncated: bool,
    pub telemetry_status: PublicTelemetryStatus,
}

impl From<TaskActivityView> for PublicActivity {
    fn from(value: TaskActivityView) -> Self {
        Self {
            latest_text_tail: value.latest_text_tail,
            latest_text_truncated: value.latest_text_truncated,
            tool_calls_last_60s: value.tool_calls_last_60s,
            in_flight_tool_count: value.in_flight_tool_count,
            oldest_in_flight_tool_age_ms: value.oldest_in_flight_tool_age_ms,
            last_activity_age_ms: value.last_activity_age_ms,
            model_request_active: value.model_request_active,
            model_activity: value.model_activity.map(Into::into),
            diagnostics: value.diagnostics.into_iter().map(Into::into).collect(),
            diagnostics_truncated: value.diagnostics_truncated,
            telemetry_status: match value.telemetry_status {
                TelemetryStatusView::Healthy => PublicTelemetryStatus::Healthy,
                TelemetryStatusView::Degraded => PublicTelemetryStatus::Degraded,
                TelemetryStatusView::Unavailable => PublicTelemetryStatus::Unavailable,
            },
        }
    }
}

#[derive(Debug, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct AgentWaitOutput {
    pub task: PublicTaskHeader,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_requests: Vec<PublicPendingRequest>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activity: Option<PublicActivity>,
    pub result: Option<PublicResult>,
    pub timed_out: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_receipt: Option<PublicMessageReceipt>,
}

/// List-mode wait response: FLAT on the wire — one key per distinct awaited
/// agent id (public numeric id) carrying that agent's ordinary wait output,
/// plus one `error` key collecting problematic ids (`duplicated`,
/// `unknown_agent`). A duplicated id still carries its wait body under its
/// own key; the repetition is only flagged in `error`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct AgentWaitManyOutput {
    #[serde(flatten)]
    pub waits: std::collections::BTreeMap<String, AgentWaitElement>,
    /// Problematic ids and why they were not awaited normally; omitted from
    /// the wire when empty.  Option (not skip_serializing_if on a required
    /// map) so the GENERATED schema leaves the key out of `required`: MCP
    /// host clients validate structured output against the declared schema,
    /// and a schema-required `error` would reject every successful response
    /// that legitimately omits it (observed: dsh-mcp-client failing the
    /// whole list-mode wait on the missing `error` key).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<std::collections::BTreeMap<String, String>>,
}

/// Value under each id key: the ordinary per-agent wait output.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum AgentWaitElement {
    Wait(Box<AgentWaitOutput>),
}

/// Output schema marker for the wait tool: the declared schema accepts both
/// response forms (the scalar single-agent object and the list-mode keyed
/// object). Only the JsonSchema derive is used; serialization goes through
/// the handler's concrete value.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(untagged)]
#[allow(dead_code)]
pub enum AgentWaitAnyOutput {
    Single(AgentWaitOutput),
    Many(AgentWaitManyOutput),
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct PublicMessageReceipt {
    pub message_id: String,
    pub state: String,
    pub failure_code: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PublicMessageDisposition {
    Queued,
    Delivered,
    AlreadyDelivered,
    Failed,
}

#[derive(Debug, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct AgentSendOutput {
    pub message_id: String,
    pub disposition: PublicMessageDisposition,
}

#[derive(Debug, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct AgentRespondOutput {
    pub disposition: PublicResponseDisposition,
    pub requested_decision: PublicDecision,
    pub effective_decision: PublicDecision,
    pub policy_overrode: bool,
    pub policy_reason_code: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct AgentStateOutput {
    pub task: PublicTaskHeader,
}

#[derive(Debug, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct AgentResultOutput {
    pub task: PublicTask,
    pub result: Option<PublicResult>,
    /// Present only for a failed terminal result whose runtime version differs
    /// from the expected version; carries the byte-exact advisory.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instruction: Option<String>,
}

#[cfg(test)]
mod effort_projection_tests {
    use super::*;
    use crate::agent_status::ProbeScope;
    use crate::rpc::AgentEffortSelectionCapabilityView;

    fn scope_status() -> crate::rpc::AgentScopeStatusView {
        crate::rpc::AgentScopeStatusView {
            runtime_path: None,
            state: crate::rpc::ComponentStateView::Unknown,
            scope: ProbeScope::default(),
            version: None,
            checked_at_ms: None,
            reason: None,
        }
    }

    fn status(agent: &str, supported: bool) -> AgentStatusView {
        AgentStatusView {
            required_version: None,
            version_mismatch: None,
            agent: agent.into(),
            config_revision: 1,
            configured: true,
            enabled: supported,
            spawn_supported: supported,
            transport_support: crate::rpc::AgentTransportSupportView {
                transport: crate::rpc::AgentTransportView::ZcodeAppServer,
                probe: true,
                spawn: supported,
            },
            permission_modes: Vec::new(),
            model_selection: crate::rpc::AgentModelSelectionCapabilityView {
                supported,
                mode: crate::rpc::AgentModelSelectionModeView::CatalogToken,
            },
            effort_selection: AgentEffortSelectionCapabilityView {
                supported,
                mode: crate::rpc::AgentEffortSelectionModeView::PassthroughToken,
            },
            models: None,
            local: scope_status(),
            auth: scope_status(),
            hi: scope_status(),
        }
    }

    #[test]
    fn public_status_mirrors_effort_selection_and_input_identity_effort() {
        let mut view = status("zcode", true);
        view.effort_selection.mode = crate::rpc::AgentEffortSelectionModeView::ClosedSet;
        let projected = PublicAgentStatus::from(view.clone());
        assert_eq!(projected.effort_selection.supported, true);
        assert!(matches!(
            projected.effort_selection.mode,
            PublicEffortSelectionMode::ClosedSet
        ));
        // Passthrough mode and the unsupported state both survive the mirror.
        view.effort_selection.mode = crate::rpc::AgentEffortSelectionModeView::PassthroughToken;
        view.effort_selection.supported = false;
        let projected = PublicAgentStatus::from(view);
        assert_eq!(projected.effort_selection.supported, false);
        assert!(matches!(
            projected.effort_selection.mode,
            PublicEffortSelectionMode::PassthroughToken
        ));

        // The public task projection carries the admitted effort slot.
        let task = TaskView {
            agent_id: "10000001".into(),
            status: "queued".into(),
            session_id: None,
            input_identity: crate::rpc::InputIdentityView {
                subagent: Some("zcode".into()),
                config_revision: Some(1),
                adapter_version: Some("test".into()),
                model: None,
                model_source: Some("native".into()),
                effort: Some("high".into()),
                workspace_path: Some("/tmp/repo".into()),
                permission_mode: Some("plan".into()),
            },
        };
        let header = PublicTaskHeader::try_from(task.clone()).unwrap();
        assert_eq!(
            serde_json::to_value(header).unwrap(),
            serde_json::json!({"agent_id":10000001,"status":"queued"})
        );
        let listed = ListedTask::try_from(task.clone()).unwrap();
        assert_eq!(
            serde_json::to_value(listed).unwrap(),
            serde_json::json!({"agent_id":10000001,"status":"queued","subagent":"zcode"})
        );
        let public = PublicTask::try_from(task).unwrap();
        assert_eq!(public.input_identity.effort.as_deref(), Some("high"));
        let encoded = serde_json::to_value(&public).unwrap();
        assert_eq!(encoded["input_identity"]["effort"], "high");
    }
}

#[cfg(test)]
mod public_result_reason_tests {
    use super::*;
    use crate::rpc::TaskResultView;

    fn result_view(reason: Option<&str>) -> TaskResultView {
        TaskResultView {
            outcome: TaskOutcome::Failed,
            final_text: "model selection was rejected: unknown model: foo".into(),
            partial: true,
            offset: 0,
            total_bytes: 51,
            next_offset: None,
            reason_code: reason.map(str::to_owned),
            failure_message: None,
        }
    }

    #[test]
    fn public_result_only_forwards_known_reason_codes() {
        let rejected = PublicResult::try_from(result_view(Some("MODEL_REJECTED"))).unwrap();
        let encoded = serde_json::to_value(&rejected).unwrap();
        assert_eq!(encoded["reason_code"], "MODEL_REJECTED");

        let completed = PublicResult::try_from(result_view(None)).unwrap();
        let encoded = serde_json::to_value(&completed).unwrap();
        assert!(encoded.get("reason_code").is_none());
    }

    #[test]
    fn public_result_only_forwards_present_failure_messages() {
        let detail = r#"{"stage":"runtime_terminal","error_code":"RUNTIME_TERMINAL","stderr_tail":"401"}"#;
        let mut view = result_view(Some("RUNTIME_TERMINAL"));
        view.failure_message = Some(detail.into());
        let public = PublicResult::try_from(view).unwrap();
        let encoded = serde_json::to_value(&public).unwrap();
        assert_eq!(encoded["failure_message"], detail);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(encoded["failure_message"].as_str().unwrap())
                .unwrap()["stderr_tail"],
            "401"
        );

        let completed = PublicResult::try_from(result_view(None)).unwrap();
        let encoded = serde_json::to_value(&completed).unwrap();
        assert!(encoded.get("failure_message").is_none());
    }

    #[test]
    fn first_and_last_pages_keep_byte_positions_independent_of_partial() {
        for (offset, next_offset, text) in [(0, Some(3), "中"), (3, None, "文")] {
            let mut page = result_view(None);
            page.offset = offset;
            page.total_bytes = 6;
            page.next_offset = next_offset;
            page.final_text = text.into();
            let value = serde_json::to_value(PublicResult::try_from(page).unwrap()).unwrap();
            assert_eq!(value["offset"], offset);
            assert_eq!(value["total_bytes"], 6);
            assert_eq!(value["next_offset"], serde_json::json!(next_offset));
            assert_eq!(value["partial"], true);
        }
    }
}

#[cfg(test)]
mod observation_contract_tests {
    use super::*;
    use crate::observation::{ObservationSnapshot, ObservedCallStatus};

    fn source(
        protocol: external_contract::events::SourceProtocol,
        channel: external_contract::events::PublicReasoningChannel,
    ) -> crate::observation::PublicReasoningSource {
        crate::observation::PublicReasoningSource { protocol, channel }
    }

    #[test]
    fn observed_reasoning_projects_the_typed_native_source_and_matches_the_schema() {
        let schema: serde_json::Value =
            serde_json::from_str(include_str!("../../../../schema/observation.schema.json"))
                .unwrap();
        let validator = jsonschema::validator_for(&schema).unwrap();
        for (observed, expected) in [
            (
                Some(source(
                    external_contract::events::SourceProtocol::ZcodeSession,
                    external_contract::events::PublicReasoningChannel::Summary,
                )),
                "zcode_session",
            ),
            (
                Some(source(
                    external_contract::events::SourceProtocol::DshAcpV1,
                    external_contract::events::PublicReasoningChannel::Thought,
                )),
                "dsh_acp_v1",
            ),
            (None, ""),
        ] {
            let snapshot = ObservationSnapshot::unavailable();
            let mut reasoning = snapshot.reasoning;
            reasoning.text = "中🙂".repeat(100);
            let view = TaskObservationView {
                schema: OBSERVATION_SCHEMA.into(),
                agent_id: "10000000".into(),
                count_scope: "agent_lifetime".into(),
                tools: snapshot.tools,
                reasoning: observed.map(|source| {
                    reasoning.source = Some(source);
                    reasoning
                }),
                coverage: snapshot.coverage,
            };
            let output = AgentObserveOutput::try_from(view.clone()).unwrap();
            let value = serde_json::to_value(output).unwrap();
            assert!(validator.is_valid(&value), "{value}");
            if view.reasoning.is_none() {
                assert!(value["reasoning"].is_null());
                let mut false_coverage = view;
                false_coverage.coverage.reasoning_complete = true;
                assert!(AgentObserveOutput::try_from(false_coverage).is_err());
            } else {
                assert_eq!(
                    value["reasoning"]["text"].as_str().unwrap().chars().count(),
                    200
                );
                assert_eq!(value["reasoning"]["source"]["protocol"], expected);
                let mut oversized = view;
                oversized.reasoning.as_mut().unwrap().text.push('x');
                assert!(AgentObserveOutput::try_from(oversized).is_err());
            }
        }
    }

    #[test]
    fn recent_call_status_distinguishes_finished_from_succeeded_and_decodes_legacy_frames() {
        let snapshot = ObservationSnapshot::unavailable();
        let mut call = crate::observation::ObservedCall {
            status: ObservedCallStatus::Finished,
            seq: 1,
            tool_call_id: "call-1".into(),
            arguments: serde_json::Map::new(),
            arguments_truncated: false,
            redacted_fields: 0,
        };
        let view = TaskObservationView {
            schema: OBSERVATION_SCHEMA.into(),
            agent_id: "10000000".into(),
            count_scope: "agent_lifetime".into(),
            tools: vec![crate::observation::ObservedTool {
                tool_name: "Bash".into(),
                call_count: 1,
                recent_calls: vec![call.clone()],
            }],
            reasoning: None,
            coverage: snapshot.coverage.clone(),
        };
        let output = AgentObserveOutput::try_from(view).unwrap();
        let value = serde_json::to_value(&output).unwrap();
        assert_eq!(value["tools"][0]["recent_calls"][0]["status"], "finished");
        let schema: serde_json::Value =
            serde_json::from_str(include_str!("../../../../schema/observation.schema.json"))
                .unwrap();
        assert!(jsonschema::validator_for(&schema).unwrap().is_valid(&value));

        call.status = ObservedCallStatus::Succeeded;
        let view = TaskObservationView {
            schema: OBSERVATION_SCHEMA.into(),
            agent_id: "10000000".into(),
            count_scope: "agent_lifetime".into(),
            tools: vec![crate::observation::ObservedTool {
                tool_name: "Bash".into(),
                call_count: 1,
                recent_calls: vec![call],
            }],
            reasoning: None,
            coverage: snapshot.coverage,
        };
        let value = serde_json::to_value(AgentObserveOutput::try_from(view).unwrap()).unwrap();
        assert_eq!(value["tools"][0]["recent_calls"][0]["status"], "succeeded");

        // A frame from an older daemon lacks both new optional fields; it still
        // decodes with honest defaults (no phase evidence, no source).
        let legacy = serde_json::json!({
            "schema": OBSERVATION_SCHEMA,
            "agent_id": "10000000",
            "count_scope": "agent_lifetime",
            "tools": [{
                "tool_name": "Read",
                "call_count": 1,
                "recent_calls": [{
                    "seq": 1,
                    "tool_call_id": "call-legacy",
                    "arguments": {},
                    "arguments_truncated": false,
                    "redacted_fields": 0
                }]
            }],
            "reasoning": { "text": "legacy tail", "truncated": false },
            "coverage": {
                "tool_history_complete": false,
                "reasoning_complete": false,
                "dropped_events": 0
            }
        });
        let decoded: TaskObservationView = serde_json::from_value(legacy).unwrap();
        assert_eq!(
            decoded.tools[0].recent_calls[0].status,
            ObservedCallStatus::Unknown
        );
        assert_eq!(decoded.reasoning.unwrap().source, None);
    }
}

#[cfg(test)]
mod activity_projection_tests {
    use super::*;

    #[test]
    fn public_activity_forwards_liveness_and_omits_detail_fields() {
        let empty = crate::rpc::views::task_activity_view(external_store::TaskPhase::Queued, None);
        let value = serde_json::to_value(PublicActivity::from(empty)).unwrap();
        assert!(value["last_activity_age_ms"].is_null());
        assert_eq!(value["model_request_active"], false);
        // No snapshot: the in-flight aggregate is honestly empty.
        assert_eq!(value["in_flight_tool_count"], 0);
        assert!(value["oldest_in_flight_tool_age_ms"].is_null());
        assert!(value.get("last_tool_calls").is_none());
        assert!(value.get("latest_reasoning").is_none());
        let tracker = crate::RuntimeState::new();
        for n in 0..4 {
            tracker.observe(&crate::RuntimeEnvelope::from(crate::test_support::typed_fact(external_contract::events::EventFact::ToolChanged(external_contract::events::ToolChange {
                call_id: external_contract::events::CallId(format!("c{n}")), name: Some("commandExecution".into()), category: None,
                arguments: None, phase: Some(external_contract::events::ToolPhase::Finished), outcome: Some(external_contract::events::ToolOutcome::Unknown), failure: None, denied: None,
            }))));
        }
        tracker.observe(&crate::test_support::fixture_event(external_runtime::Inbound::Message(
            external_contract::WireMessage::Event(external_contract::EventEnvelope {
                method: "session/event".into(), params: serde_json::json!({"type":"session.updated","payload":{"type":"model_request_started","requestId":"r"}}),
            }),
        )));
        let snapshot = tracker.snapshot();
        let age = snapshot.last_activity_age_ms;
        let rpc = crate::rpc::views::task_activity_view(
            external_store::TaskPhase::Running,
            Some(snapshot),
        );
        let value = serde_json::to_value(PublicActivity::from(rpc)).unwrap();
        assert_eq!(value["tool_calls_last_60s"], 4);
        assert_eq!(value["last_activity_age_ms"], serde_json::json!(age));
        assert_eq!(value["model_request_active"], true);
        // The native model phase travels as optional evidence, not a synthesized
        // wait age or attempt count.
        assert_eq!(value["model_activity"]["phase"], "started");
        assert_eq!(value["model_activity"]["request_id"], "r");
        assert!(value["model_activity"].get("retry").is_none());
        // Native finished phases close tracked calls, including unknown outcomes.
        assert_eq!(value["in_flight_tool_count"], 0);
        assert!(value["oldest_in_flight_tool_age_ms"].is_null());
        // Detail lives in observe now; the wait projection never carries it.
        assert!(value.get("last_tool_calls").is_none());
        assert!(value.get("latest_reasoning").is_none());
        let schema = serde_json::to_value(schemars::schema_for!(PublicActivity)).unwrap();
        assert_eq!(schema["properties"]["in_flight_tool_count"]["type"], "integer");
        assert_eq!(
            schema["properties"]["oldest_in_flight_tool_age_ms"]["type"],
            serde_json::json!(["integer", "null"])
        );
        assert!(schema["properties"].get("last_tool_calls").is_none());
        assert!(schema["properties"].get("latest_reasoning").is_none());
        let required = schema["required"].as_array().unwrap();
        assert!(required.contains(&serde_json::json!("in_flight_tool_count")));
        // The age is an Option field: schemars renders it nullable and leaves
        // it out of `required`, matching its null-when-empty serialization.
        assert!(!required.contains(&serde_json::json!("oldest_in_flight_tool_age_ms")));
        let validator = jsonschema::validator_for(&schema).unwrap();
        assert!(validator.is_valid(&value));
        // The removed keys are rejected by the closed public schema.
        for removed in ["last_tool_calls", "latest_reasoning"] {
            let mut invalid = value.clone();
            invalid[removed] = serde_json::json!([]);
            assert!(!validator.is_valid(&invalid));
        }
        assert!(!required.contains(&serde_json::json!("model_activity")));
        assert!(schema["properties"].get("model_activity").is_some());
        // The diagnostic summary is always present; empty means "no known
        // anomaly", never "observation complete".
        assert_eq!(value["diagnostics"], serde_json::json!([]));
        assert_eq!(value["diagnostics_truncated"], false);
        // The declared schema keeps both fields optional so a legacy daemon
        // frame that predates them still validates; this daemon always emits
        // them, as the serialized value above proves.
        assert!(schema["properties"].get("diagnostics").is_some());
        assert!(schema["properties"].get("diagnostics_truncated").is_some());
        assert!(!required.contains(&serde_json::json!("diagnostics")));
        assert!(!required.contains(&serde_json::json!("diagnostics_truncated")));
    }

    #[test]
    fn public_activity_delivers_bounded_diagnostics_with_known_and_unknown_impact() {
        let rpc = TaskActivityView {
            latest_text_tail: String::new(),
            latest_text_truncated: false,
            tool_calls_last_60s: 0,
            in_flight_tool_count: 0,
            oldest_in_flight_tool_age_ms: None,
            last_activity_age_ms: None,
            model_request_active: false,
            model_activity: None,
            diagnostics: vec![
                crate::rpc::ActivityDiagnosticView {
                    source: external_contract::events::SourceProtocol::ZcodeSession,
                    reason: "malformed".into(),
                    impact: external_contract::events::Impact::Known(vec![
                        external_contract::events::CoverageDimension::Tools,
                    ]),
                    discriminator: "tool.updated".into(),
                    count: 2,
                    last_observed_at: 1_700_000_000_123,
                },
                crate::rpc::ActivityDiagnosticView {
                    source: external_contract::events::SourceProtocol::ZcodeSession,
                    reason: "unknown_semantics".into(),
                    impact: external_contract::events::Impact::Unknown,
                    discriminator: "unrecognized".into(),
                    count: 1,
                    last_observed_at: 1_700_000_000_456,
                },
            ],
            diagnostics_truncated: true,
            telemetry_status: TelemetryStatusView::Degraded,
        };
        let value = serde_json::to_value(PublicActivity::from(rpc)).unwrap();
        assert_eq!(value["telemetry_status"], "degraded");
        assert_eq!(value["diagnostics"][0]["source"], "zcode_session");
        assert_eq!(value["diagnostics"][0]["reason"], "malformed");
        assert_eq!(
            value["diagnostics"][0]["impact"],
            serde_json::json!({"scope":"known","dimensions":["tools"]})
        );
        assert_eq!(value["diagnostics"][0]["discriminator"], "tool.updated");
        assert_eq!(value["diagnostics"][0]["count"], 2);
        assert_eq!(value["diagnostics"][0]["last_observed_at"], 1_700_000_000_123_i64);
        // Unknown impact never claims a dimension.
        assert_eq!(
            value["diagnostics"][1]["impact"],
            serde_json::json!({"scope":"unknown"})
        );
        assert_eq!(value["diagnostics_truncated"], true);
        let schema = serde_json::to_value(schemars::schema_for!(PublicActivity)).unwrap();
        let validator = jsonschema::validator_for(&schema).unwrap();
        assert!(validator.is_valid(&value), "{value}");

        // A degraded state without retained entries stays visible as degraded
        // with an empty summary; the projection fabricates nothing.
        let rpc = TaskActivityView {
            latest_text_tail: String::new(),
            latest_text_truncated: false,
            tool_calls_last_60s: 0,
            in_flight_tool_count: 0,
            oldest_in_flight_tool_age_ms: None,
            last_activity_age_ms: None,
            model_request_active: false,
            model_activity: None,
            diagnostics: Vec::new(),
            diagnostics_truncated: false,
            telemetry_status: TelemetryStatusView::Degraded,
        };
        let value = serde_json::to_value(PublicActivity::from(rpc)).unwrap();
        assert_eq!(value["telemetry_status"], "degraded");
        assert_eq!(value["diagnostics"], serde_json::json!([]));
        assert_eq!(value["diagnostics_truncated"], false);
        assert!(validator.is_valid(&value));
    }

    #[test]
    fn model_activity_presence_follows_native_evidence_and_carries_retry_detail() {
        let rpc = |model_activity| TaskActivityView {
            latest_text_tail: String::new(),
            latest_text_truncated: false,
            tool_calls_last_60s: 0,
            in_flight_tool_count: 0,
            oldest_in_flight_tool_age_ms: None,
            last_activity_age_ms: None,
            model_request_active: true,
            model_activity,
            diagnostics: Vec::new(),
            diagnostics_truncated: false,
            telemetry_status: TelemetryStatusView::Healthy,
        };
        // No native model-activity fact: the key is absent, not a zeroed object.
        let value = serde_json::to_value(PublicActivity::from(rpc(None))).unwrap();
        assert!(value.get("model_activity").is_none());

        let value = serde_json::to_value(PublicActivity::from(rpc(Some(
            crate::rpc::views::ModelActivityView {
                request_id: Some("req-7".into()),
                phase: crate::rpc::views::ModelPhaseView::RetryScheduled,
                retry: Some(crate::rpc::views::NativeRetryView {
                    will_retry: Some(true),
                    retryable: Some(true),
                    attempt: Some(2),
                    max_attempts: None,
                    next_attempt: Some(3),
                    delay_ms: Some(1_500),
                    reset_at: None,
                }),
            },
        ))))
        .unwrap();
        assert_eq!(value["model_activity"]["phase"], "retry_scheduled");
        assert_eq!(value["model_activity"]["request_id"], "req-7");
        assert_eq!(value["model_activity"]["retry"]["attempt"], 2);
        assert_eq!(value["model_activity"]["retry"]["delay_ms"], 1_500);
        // A field the source did not provide stays absent rather than null.
        assert!(value["model_activity"]["retry"].get("max_attempts").is_none());
        assert!(value["model_activity"]["retry"].get("reset_at").is_none());

        let schema = serde_json::to_value(schemars::schema_for!(PublicActivity)).unwrap();
        assert!(jsonschema::validator_for(&schema).unwrap().is_valid(&value));
    }

    #[test]
    fn public_activity_exposes_one_safe_permission_denied_summary() {
        let rpc = TaskActivityView {
            latest_text_tail: String::new(),
            latest_text_truncated: false,
            tool_calls_last_60s: 0,
            in_flight_tool_count: 0,
            oldest_in_flight_tool_age_ms: None,
            last_activity_age_ms: None,
            model_request_active: false,
            model_activity: None,
            diagnostics: vec![crate::rpc::ActivityDiagnosticView {
                source: external_contract::events::SourceProtocol::AgyStreamJson,
                reason: "permission_denied".into(),
                impact: external_contract::events::Impact::Known(vec![
                    external_contract::events::CoverageDimension::Tools,
                ]),
                discriminator: "denied_actions".into(),
                count: 1,
                last_observed_at: 1_700_000_000_999,
            }],
            diagnostics_truncated: false,
            telemetry_status: TelemetryStatusView::Healthy,
        };
        let first = serde_json::to_value(PublicActivity::from(rpc.clone())).unwrap();
        let denials = first["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|entry| entry["reason"] == "permission_denied")
            .collect::<Vec<_>>();
        assert_eq!(denials.len(), 1);
        assert_eq!(denials[0]["source"], "agy_stream_json");
        assert_eq!(denials[0]["discriminator"], "denied_actions");
        assert_eq!(denials[0]["count"], 1);
        assert_eq!(denials[0]["last_observed_at"], 1_700_000_000_999_i64);
        assert_eq!(
            denials[0]["impact"],
            serde_json::json!({"scope":"known","dimensions":["tools"]})
        );
        assert_eq!(first["diagnostics_truncated"], false);
        // Projection is a pure read: the same retained view maps identically.
        let second = serde_json::to_value(PublicActivity::from(rpc)).unwrap();
        assert_eq!(first, second);
        let schema = serde_json::to_value(schemars::schema_for!(PublicActivity)).unwrap();
        assert!(jsonschema::validator_for(&schema).unwrap().is_valid(&first));
    }
}

#[cfg(test)]
mod version_mismatch_projection_tests {
    use super::*;
    use crate::rpc::{AgentTransportSupportView, AgentTransportView, VersionMismatchView};

    fn status(version_mismatch: Option<VersionMismatchView>) -> AgentStatusView {
        let scope = crate::rpc::AgentScopeStatusView {
            runtime_path: None,
            state: crate::rpc::ComponentStateView::Ready,
            scope: crate::agent_status::ProbeScope::default(),
            version: None,
            checked_at_ms: None,
            reason: None,
        };
        AgentStatusView {
            agent: "dsh".into(),
            required_version: Some(
                external_agent_dsh::profile::PINNED_DSH_VERSION.into(),
            ),
            version_mismatch,
            config_revision: 1,
            configured: true,
            enabled: true,
            spawn_supported: true,
            transport_support: AgentTransportSupportView {
                transport: AgentTransportView::DshAcp,
                probe: true,
                spawn: true,
            },
            permission_modes: Vec::new(),
            model_selection: crate::rpc::AgentModelSelectionCapabilityView {
                supported: true,
                mode: AgentModelSelectionModeView::CatalogToken,
            },
            effort_selection: crate::rpc::AgentEffortSelectionCapabilityView {
                supported: true,
                mode: AgentEffortSelectionModeView::PassthroughToken,
            },
            models: None,
            local: scope.clone(),
            auth: scope.clone(),
            hi: scope,
        }
    }

    #[test]
    fn status_json_carries_the_byte_exact_phrase_only_for_a_known_mismatch() {
        let mismatched = PublicAgentStatus::from(status(Some(VersionMismatchView {
            expected: "0.1.5-rc.1".into(),
            observed: "0.2.0-rc.2".into(),
            instruction: crate::agent_status::VERSION_MISMATCH_INSTRUCTION.into(),
        })));
        let encoded = serde_json::to_string(&mismatched).unwrap();
        assert!(
            encoded.contains(
                "\"instruction\":\"version mismatch, it may not work as expected\""
            ),
            "{encoded}"
        );
        assert!(encoded.contains("\"expected\":\"0.1.5-rc.1\""));
        assert!(encoded.contains("\"observed\":\"0.2.0-rc.2\""));

        // Matched or unknown comparisons project no advisory at all (the
        // status computation feeds `None` for both cases; a matched pair never
        // produces a mismatch view).
        let public = PublicAgentStatus::from(status(None));
        let encoded = serde_json::to_string(&public).unwrap();
        assert!(
            !encoded.contains(crate::agent_status::VERSION_MISMATCH_INSTRUCTION),
            "{encoded}"
        );
        assert!(!encoded.contains("\"version_mismatch\":{"), "{encoded}");
    }

    #[test]
    fn mismatch_comparison_requires_both_sides_and_inequality() {
        use crate::agent_status::{expected_version, version_mismatch};
        assert_eq!(
            expected_version("dsh", None).as_deref(),
            Some(external_agent_dsh::profile::PINNED_DSH_VERSION)
        );
        assert_eq!(
            expected_version("codex", Some("1.2.3")).as_deref(),
            Some("1.2.3")
        );
        assert_eq!(expected_version("zcode", None), None);
        assert!(version_mismatch(None, Some("1.0.0")).is_none());
        assert!(version_mismatch(Some("1.0.0"), None).is_none());
        assert!(version_mismatch(Some("1.0.0"), Some("1.0.0")).is_none());
        assert!(version_mismatch(Some("1.0.0"), Some("1.0.1")).is_some());
    }
}

#[cfg(test)]
mod wait_many_schema_tests {
    use super::*;
    use schemars::schema_for;

    fn completed_wait() -> crate::rpc::TaskWaitBody {
        let mut activity =
            crate::rpc::views::task_activity_view(external_store::TaskPhase::Terminal, None);
        activity.telemetry_status = TelemetryStatusView::Healthy;
        crate::rpc::TaskWaitBody {
            task: TaskHeaderView {
                agent_id: "10000001".into(),
                status: "completed".into(),
            },
            pending_requests: vec![],
            activity,
            result: Some(TaskResultView {
                outcome: TaskOutcome::Completed,
                final_text: "好".into(),
                partial: false,
                offset: 0,
                total_bytes: 3,
                next_offset: None,
                reason_code: None,
                failure_message: None,
            }),
            timed_out: false,
            message_receipt: None,
        }
    }

    #[test]
    fn compact_wait_validates_in_both_shapes() {
        let expected = serde_json::json!({
            "task": {"agent_id":10000001,"status":"completed"},
            "result": {"outcome":"COMPLETED","final_text":"好","partial":false,"next_offset":null},
            "timed_out":false
        });
        let scalar = AgentWaitOutput::try_from(completed_wait()).unwrap();
        assert_eq!(serde_json::to_value(scalar).unwrap(), expected);
        let many = serde_json::to_value(many_output(None)).unwrap();
        assert_eq!(many["10000001"], expected);
        let schema = serde_json::to_value(schema_for!(AgentWaitAnyOutput)).unwrap();
        let validator = jsonschema::validator_for(&schema).unwrap();
        assert!(validator.is_valid(&expected));
        assert!(validator.is_valid(&many));
    }

    #[test]
    fn wait_preserves_running_failed_and_anomalous_activity() {
        let project =
            |body| serde_json::to_value(AgentWaitOutput::try_from(body).unwrap()).unwrap();
        let mut running = completed_wait();
        running.result = None;
        running.task.status = "running".into();
        running.timed_out = true;
        running.activity.latest_text_tail = "working".into();
        let value = project(running);
        assert_eq!(value["activity"]["latest_text_tail"], "working");
        assert_eq!(value["timed_out"], true);
        assert_eq!(value.get("result"), Some(&serde_json::Value::Null));

        let mut failed = completed_wait();
        failed.task.status = "failed".into();
        let result = failed.result.as_mut().unwrap();
        result.outcome = TaskOutcome::Failed;
        result.failure_message = Some("failure".into());
        let value = project(failed);
        assert!(value.get("activity").is_some());
        assert_eq!(value["result"]["failure_message"], "failure");

        let mut body = completed_wait();
        body.activity.model_activity = Some(crate::rpc::ModelActivityView {
            request_id: None,
            phase: crate::rpc::ModelPhaseView::StreamStalled,
            retry: None,
        });
        assert_eq!(
            project(body)["activity"]["model_activity"]["phase"],
            "stream_stalled"
        );
        let mut body = completed_wait();
        body.activity
            .diagnostics
            .push(crate::rpc::ActivityDiagnosticView {
                source: external_contract::events::SourceProtocol::ZcodeSession,
                reason: "malformed".into(),
                impact: external_contract::events::Impact::Unknown,
                discriminator: "tool.updated".into(),
                count: 1,
                last_observed_at: 123,
            });
        assert_eq!(
            project(body)["activity"]["diagnostics"][0]["reason"],
            "malformed"
        );
    }

    fn many_output(error: Option<std::collections::BTreeMap<String, String>>) -> AgentWaitManyOutput {
        let mut waits = std::collections::BTreeMap::new();
        waits.insert(
            "10000001".to_owned(),
            AgentWaitElement::Wait(Box::new(
                AgentWaitOutput::try_from(completed_wait()).unwrap(),
            )),
        );
        AgentWaitManyOutput { waits, error }
    }

    #[test]
    fn wait_many_schema_does_not_require_the_error_key() {
        // The declared output schema must accept a successful list-mode
        // response that legitimately omits `error` (it is only present when
        // an id was duplicated or unknown).  skip_serializing_if on a
        // required map keeps the key in schema `required`, and MCP host
        // clients that validate structured output against the schema then
        // reject every successful response (observed: dsh-mcp-client).
        let schema = schema_for!(AgentWaitManyOutput);
        let root = serde_json::to_value(&schema).unwrap();
        let required = root["required"].as_array().cloned().unwrap_or_default();
        assert!(
            !required.iter().any(|v| v == "error"),
            "error must not be schema-required: {required:?}"
        );
    }

    #[test]
    fn wait_many_success_wire_omits_error_and_error_wire_carries_it() {
        let success = serde_json::to_value(many_output(None)).unwrap();
        assert!(success.get("error").is_none(), "{success}");
        assert!(success.get("10000001").is_some());

        let mut error = std::collections::BTreeMap::new();
        error.insert("10000002".to_owned(), "unknown_agent".to_owned());
        let flagged = serde_json::to_value(many_output(Some(error))).unwrap();
        assert_eq!(
            flagged["error"]["10000002"].as_str(),
            Some("unknown_agent")
        );
    }
}

#[cfg(test)]
mod wait_many_schema_settings_probe {
    use super::*;
    use schemars::generate::SchemaSettings;

    #[test]
    fn draft202012_generator_option_field_is_not_required() {
        let generator = SchemaSettings::draft2020_12().into_generator();
        let schema = generator.into_root_schema_for::<AgentWaitManyOutput>();
        let root = serde_json::to_value(&schema).unwrap();
        let required = root["required"].as_array().cloned().unwrap_or_default();
        assert!(
            !required.iter().any(|v| v == "error"),
            "draft2020-12 generator must not require error: {required:?} — full: {root}"
        );
    }
}

#[cfg(test)]
mod status_models_schema_tests {
    use super::*;

    fn status(agent: &str) -> AgentStatusView {
        AgentStatusView {
            required_version: None,
            version_mismatch: None,
            agent: agent.into(),
            config_revision: 1,
            configured: true,
            enabled: true,
            spawn_supported: true,
            transport_support: crate::rpc::AgentTransportSupportView {
                transport: crate::rpc::AgentTransportView::CodexAppServer,
                probe: true,
                spawn: true,
            },
            permission_modes: Vec::new(),
            model_selection: crate::rpc::AgentModelSelectionCapabilityView {
                supported: true,
                mode: crate::rpc::AgentModelSelectionModeView::CatalogToken,
            },
            effort_selection: crate::rpc::AgentEffortSelectionCapabilityView {
                supported: true,
                mode: crate::rpc::AgentEffortSelectionModeView::ClosedSet,
            },
            models: None,
            local: crate::rpc::AgentScopeStatusView {
                runtime_path: None,
                state: crate::rpc::ComponentStateView::Unknown,
                scope: crate::agent_status::ProbeScope::default(),
                version: None,
                checked_at_ms: None,
                reason: None,
            },
            auth: crate::rpc::AgentScopeStatusView {
                runtime_path: None,
                state: crate::rpc::ComponentStateView::Unknown,
                scope: crate::agent_status::ProbeScope::default(),
                version: None,
                checked_at_ms: None,
                reason: None,
            },
            hi: crate::rpc::AgentScopeStatusView {
                runtime_path: None,
                state: crate::rpc::ComponentStateView::Unknown,
                scope: crate::agent_status::ProbeScope::default(),
                version: None,
                checked_at_ms: None,
                reason: None,
            },
        }
    }

    #[test]
    fn agent_status_schema_does_not_require_the_models_key() {
        // The same schemars lesson as the wait `error` key: an Option field
        // stays out of `required`, so hosts validating structured output
        // accept a status response for a never-discovered subagent.
        let schema = schemars::schema_for!(PublicAgentStatus);
        let root = serde_json::to_value(&schema).unwrap();
        let required = root["required"].as_array().cloned().unwrap_or_default();
        assert!(
            !required.iter().any(|v| v == "models"),
            "models must not be schema-required: {required:?}"
        );
    }

    #[test]
    fn models_block_wire_is_absent_until_discovered_and_present_after() {
        let undecorated = PublicAgentStatus::from(status("codex"));
        let encoded = serde_json::to_value(&undecorated).unwrap();
        assert!(
            encoded.get("models").is_none(),
            "undiscovered agent must omit models entirely: {encoded}"
        );

        let mut discovered = status("codex");
        discovered.models = Some(crate::rpc::AgentModelsStatusView {
            supported: true,
            tokens: vec!["gpt-6-luna".into()],
            source: "codex_app_server_model_list".into(),
            version: Some("0.163.0".into()),
            checked_at_ms: 42,
            reason: None,
        });
        let projected = PublicAgentStatus::from(discovered);
        let encoded = serde_json::to_value(&projected).unwrap();
        let models = encoded.get("models").expect("discovered agent projects models");
        assert_eq!(models["supported"], serde_json::json!(true));
        assert_eq!(models["tokens"], serde_json::json!(["gpt-6-luna"]));
        assert_eq!(models["source"], serde_json::json!("codex_app_server_model_list"));
        assert_eq!(models["version"], serde_json::json!("0.163.0"));
        assert_eq!(models["checked_at_ms"], serde_json::json!(42));
        assert!(models.get("reason").is_none(), "success omits reason");

        // Degraded wire keeps the block with a bounded reason.
        let mut degraded = status("codex");
        degraded.models = Some(crate::rpc::AgentModelsStatusView {
            supported: false,
            tokens: Vec::new(),
            source: "codex_app_server_model_list".into(),
            version: None,
            checked_at_ms: 43,
            reason: Some("stale_config_revision".into()),
        });
        let encoded = serde_json::to_value(PublicAgentStatus::from(degraded)).unwrap();
        let models = encoded.get("models").expect("degraded evidence still projects");
        assert_eq!(models["supported"], serde_json::json!(false));
        assert_eq!(models["reason"], serde_json::json!("stale_config_revision"));
    }

    #[test]
    fn status_input_defaults_probe_false_and_rejects_unknown_fields() {
        // Deserialization contract: `{}` and omission default to passive;
        // a typo'd field is refused instead of silently ignored.
        let passive: StatusInput = serde_json::from_str("{}").unwrap();
        assert!(!passive.probe);
        let active: StatusInput = serde_json::from_str(r#"{"probe":true}"#).unwrap();
        assert!(active.probe);
        assert!(serde_json::from_str::<StatusInput>(r#"{"probe":"yes"}"#).is_err());
        assert!(serde_json::from_str::<StatusInput>(r#"{"models":true}"#).is_err());
    }
}
