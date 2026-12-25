# MCP 工具与字段设计说明

本文说明本项目对外注册的全部 10 个 MCP 工具，以及每个输入、输出字段的使用时机、存在理由和省略／移除影响。

## 0. 调用宿主、子代理与实例边界

MCP 调用链中的上游应用称为 `host`，被调度执行的目标称为 `subagent`，连接目标协议的内部实现称为 `adapter`。例如，Codex 是一个 host，ZCode、DSH 和 Codex 是 subagent；它们不是同一层的“agent”。

Host 接入不是注册制：本机任意 MCP client 都可以作为 `custom` host 直接连接
facade 并调用公开工具。`codex` 是拥有产品特定安装和自动升级协调能力的内置 host；
Codex 支持 plugin 和直接 MCP 两种安装方式。host 注册只服务于这些宿主集成操作，
不能作为 MCP 调用或 `spawn` 的前置条件。服务端不得因为 client 没有对应的
`hosts` 条目而拒绝公开工具调用。

实例能力目前不对称：

- `host.codex` 支持多个 instance。每个 instance 由一个独立的 Codex `home` 标识，安装绑定使用 `hosts.codex.installations[].home`；状态、升级同步和解绑必须按 home 分开处理。
- `host.custom` 表示未注册的本机 MCP client。它不要求持久化 instance，也没有 Codex home、安装或自动升级绑定；每个连接按 MCP session 处理。
- 每个 `subagent` 名称目前只支持单一 instance。`subagents.zcode`、`subagents.dsh`、`subagents.codex` 和 `subagents.agy` 分别描述一个受管 runtime/home；`spawn` 的 `subagent` 选择的是名称，不是 instance ID。当前协议不承诺同名 subagent 的多实例路由、实例选择或实例级故障隔离。

这意味着 `codex_home` 是 host 安装绑定信息，不是产品顶层运行时配置；不能把多个 Codex home 的能力误解为 subagent 多实例能力。

范围是当前仓库源码定义的公开接口；不代表某台机器正在运行的 daemon 已更新到这些代码。本文依据源码、schema 和测试静态核对，未重新编译或调用已安装服务。

## 1. 阅读约定与权威来源

- **输入必填**：调用时缺少会被反序列化或业务校验拒绝。
- **输入可选**：允许省略，采用下表默认行为；不代表允许显式传 `null`。
- **条件必填**：只有特定调用场景必须提供。
- **输出 `T/null`**：当前实现输出该键，但没有值时为 `null`。部分生成 schema 为兼容旧结果允许键缺失；消费者应兼容缺失。
- **输出 `T/省略`**：没有值时不序列化该键。
- **移除影响**：指从公开接口永久删除字段后的能力或兼容性损失，是基于当前实现的设计分析，不是已经执行的改动。

并非每个字段都是执行任务的硬性前提。标为“诊断”的字段主要用于排障、解释和审计；标为“便利”的字段可能由其他字段推导或额外调用替代。删除任何公开字段前仍需处理依赖它的消费者；下文不会把兼容性要求等同于所有字段都不可精简。

权威来源：

| 内容 | 源码／契约 |
|---|---|
| 工具清单、输入、输出、注册和错误映射 | [mcp.rs](../crates/external-daemon/src/mcp.rs) 及其子模块：[schemas.rs](../crates/external-daemon/src/mcp/schemas.rs)、[views.rs](../crates/external-daemon/src/mcp/views.rs)、[tools.rs](../crates/external-daemon/src/mcp/tools.rs) |
| 分页、等待、消息、请求响应的实际语义 | [handlers.rs](../crates/external-daemon/src/rpc/handlers.rs)：`RpcService`、[wait.rs](../crates/external-daemon/src/rpc/wait.rs)、[views.rs](../crates/external-daemon/src/rpc/views.rs)：`result_page_bounds` |
| 仓库和写入范围约束 | [general.rs](../crates/external-core/src/general.rs)：`canonical_general_repository`、`validate_manifest`、`validate_write_scope` |
| 共享类型化事件模型、错误与覆盖合同 | [event-model.md](event-model.md) |
| 静态公共契约摘要 | [external-subagent-public-api.json](../schema/external-subagent-public-api.json) |
| observe 的完整输出 schema | [observation.schema.json](../schema/observation.schema.json) |

兼容性说明：observe 的完整输出 schema 文件名与内部序列化信封标识均为中性名称（[`observation.schema.json`](../schema/observation.schema.json)、`external-subagent-observation/1.1`，由 `OBSERVATION_SCHEMA` 常量统一定义）。存储/线路/环境字面量同样使用中性名称：任务会话标识为 `session_id`，daemon socket 环境变量为 `EXTERNAL_SUBAGENT_SOCKET`。

`tools/list` 的输入和输出 schema 主要由 Rust 类型生成；输出 schema 接受成功对象或公共错误对象。静态公共契约 JSON 不是全部运行时 schema 的完整副本。

**CLI 与 MCP**：下文以 MCP 为准。`spawn`、`list`、`wait`、`cancel`、`close`、`result` 的精简规则也适用于 CLI（含 `spawn` 别名 `create`），不改输入和 daemon RPC。MCP 从 `result.structuredContent` 读取业务对象；CLI 从成功信封 `{ok, product, command, result}` 的 `result` 读取，例如独立 `result` 命令的正文在 `result.result.final_text`。两者的 `agent_id` 都是数字。不要假设所有接口相同：例如只有 CLI 的 `list` 接受 `workspace` 作为 `repository` 的别名，状态视图也不同（§4）。CLI 投影见 [rpc.mjs](../cli/rpc.mjs) 的 `projectDaemonResult`。

**旧客户端迁移**：不要依赖固定字段数或 `spawn.instruction`；保存 `agent_id` 后调用 `wait`。列表优先读 `tasks[].subagent`，兼容旧版时可回退到 `input_identity.subagent`；需要完整任务信息改读独立 `result.task`，不必等到终态。缺失的 `pending_requests` 按空列表处理，回执、活动、诊断和提示按需读取；结果分页只看 `next_offset`，保留对旧版显式 `null` 和单页元数据的兼容。

`list.repository` 在生成 schema、静态 schema 和 handler 中均要求提供。已知需按实现理解的差异：静态 JSON 允许 `list.phase/outcome/cursor=null`，实际自定义反序列化拒绝显式 `null`。调用方应省略无过滤条件的键。某些生成 schema 对 `Option<T>` 的可空表达也不能替代实际反序列化约束。

## 2. 协议外层与通用输入约束

典型调用（完成 MCP 初始化之后）：

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "tools/call",
  "params": {
    "name": "external_subagent_wait",
    "arguments": { "agent_id": 12345678, "wait_time": 30 }
  }
}
```

| 字段 | 何时使用／为什么存在 | 缺少或移除影响 |
|---|---|---|
| `jsonrpc` | 每个 JSON-RPC 消息，值为 `2.0`；声明协议版本 | 消息不符合该协议 |
| `id` | 每次请求的关联 ID，匹配响应及取消通知 | 无法按普通请求可靠关联响应；通知不能替代工具调用 |
| `method` | 工具调用为 `tools/call`，发现工具为 `tools/list` | 无法分派协议操作 |
| `params.name` | 指定完整工具名 | 无法选择工具 |
| `params.arguments` | 承载工具参数；无参数工具传 `{}` | 有必填输入时无法执行；本文统一显式传对象 |

成功结果中的业务对象放在 `result.structuredContent`；SDK 还提供文本 `result.content`。工具执行失败使用 `result.isError=true` 和 `structuredContent.error`。成功时 `isError` 为 false 或由 SDK 省略，不能要求它一定出现。协议、未知工具或参数反序列化错误也可能在进入 handler 前返回 JSON-RPC 顶层 `error`，不保证全部符合业务错误结构。

| 响应外层字段 | 何时使用／为什么存在 | 移除影响 |
|---|---|---|
| `id`、`jsonrpc` | 响应与请求关联、协议标识 | 破坏协议处理 |
| `result` | 成功处理协议请求后的 MCP 工具响应容器 | 无法承载工具返回 |
| `result.structuredContent` | 程序消费结构化业务字段 | 只能解析文本，失去稳定类型入口 |
| `result.content[].type` | 标识内容块类型；本接口通常为 `text` | 内容块无法按 MCP 类型解释 |
| `result.content[].text` | 供文本消费者使用；业务错误保留有界 legacy 文本 | 影响仅支持文本的客户端；错误细节可能减少 |
| `result.isError` | 区分业务成功和工具执行失败 | 仅按协议成功判断的调用方可能把失败当成功 |
| 顶层 `error` | JSON-RPC／框架层失败，含协议定义的 `code/message`，可能有 `data` | 协议故障无法按标准报告；不是本文业务 `error` 的替代字段 |

所有工具输入拒绝未声明字段。所有 `agent_id` 是 **10000000–99999999 的整数**，标识持久化任务，不是 subagent 名、上游会话 ID 或字符串。下文 `integer` 均指 JSON 整数；计数、偏移为非负值，另有说明除外。

除 `wait.message_id` 明确允许 `null`，下文可选输入应通过省略表达未提供，不应传 `null`。

## 3. 工具目录

| 工具 | 用途 | MCP annotations |
|---|---|---|
| `external_subagent_status` | 系统就绪、subagent 能力和身份 | 幂等；非纯只读：自动执行无模型调用的 local 层探测；`probe=true` 额外执行有界、无 prompt 的模型目录发现 |
| `external_subagent_spawn` | 提交任务 | 非只读、非幂等 |
| `external_subagent_wait` | 有界等待可处理请求或终态结果 | 只读、幂等 |
| `external_subagent_observe` | 疑似循环时查看观测事实 | 只读、幂等 |
| `external_subagent_list` | 限定仓库范围列出任务 | 只读、幂等 |
| `external_subagent_send` | 按 queue/steer 模式投递补充指令 | 非只读、非幂等 |
| `external_subagent_respond` | 响应权限或用户问题 | 非只读、幂等 |
| `external_subagent_cancel` | 取消任务，保留历史 | 非只读、破坏性、幂等 |
| `external_subagent_result` | 分页取终态结果正文 | 只读、幂等 |
| `external_subagent_close` | 关闭任务并回收运行资源 | 非只读、破坏性、幂等 |

所有工具的 `open_world_hint=false`；annotations 是接口提示，不能取代实际权限校验。以下各节列出的返回均为成功时的 `structuredContent`。

## 4. external_subagent_status

输入为可选对象 `{ "probe"?: boolean }`（缺省、`{}` 与完全不带参数等价，`probe` 默认 `false`）。`probe=false` 时行为与历史零参数契约一致：被动投影已记录的证据，daemon 自动为每个已配置 subagent 执行 local 层探测（仅运行 runtime 的版本命令，不发起任何模型调用）。`probe=true` 时，daemon 先为每个已配置 subagent 并行执行一次有界、无 prompt、无模型调用的模型目录发现（zcode session/create settings、codex app-server `model/list`、dsh ACP `models/list`、agy `agy models`），把证据记录后返回同一状态形状——发现失败作为证据记录（`supported=false` + 有界 reason），不是工具错误。`auth`/`hi` 层仍需显式 probe（hi 探测会真实发送一条最小提示词），状态读取也不代替真实执行验收。MCP 状态只保留路由／能力／就绪信息；部署身份（artifact 路径、配置模型来源）、配置版本、适配器传输细节和逐 scope 探测证据（scope 路径、版本、检查时间、原因）属于操作员诊断，保留在 daemon RPC 视图中，由既有 CLI `diagnose`（以及 `status --verbose`、`subagents status`）读取。

### 4.1 顶层输出

| 字段 | 类型 | 何时使用／存在理由 | 移除影响 |
|---|---|---|---|
| `mcp_version` | string | 诊断：记录服务报告的版本 | 降低版本排障能力；它本身不是兼容性协商开关 |
| `components` | map<string, ComponentState> | 判断各组件就绪情况 | 无法定位哪层不可用 |
| `capabilities` | Capabilities | 构造有界调用和了解观测能力 | 客户端只能硬编码限制 |
| `subagents` | SubagentStatus[] | 选择 subagent 前查看启用、启动、权限和模型能力 | 容易提交不受支持的组合 |

`ComponentState = READY | DEGRADED | UNAVAILABLE | UNKNOWN`。

`components` 键语义：`daemon`/`store`/`scheduler` 是 daemon 自身事实；`runtime` 是所有 enabled subagent 的 local 层探测聚合（runtime 二进制是否可执行且版本可读）；`driver` 是 spawn 通道聚合（enabled 且 `spawn_supported` 的 subagent 的 local 层，无任何开放通道时为 UNKNOWN）；`model_auth` 是所有 enabled subagent 的 auth 证据聚合——只有 zcode 的 hi 探测会记录真实 auth 证据，未显式探测时诚实保持 UNKNOWN；`facade` 在 MCP 视图恒为 READY（本响应正由转发中的 facade 投影，响应可读即 facade 存活），而 daemon RPC 视图（CLI 读取）中为 UNKNOWN（facade 是各 MCP host 按需启动的 stdio 子进程，daemon 无法观察）。聚合规则：全部 READY → READY；全部 UNAVAILABLE → UNAVAILABLE；空集或全部 UNKNOWN → UNKNOWN；任何混合 → DEGRADED。

### 4.2 capabilities

| 字段 | 类型 | 何时使用／存在理由 | 移除影响 |
|---|---|---|---|
| `max_rpc_request_frame_bytes` | integer | 发送较长 prompt 时了解内部 RPC 帧上限 | 更容易超过边界；该值不是正文可用字节数 |
| `max_rpc_response_frame_bytes` | integer | 评估有界响应；包含编码和元数据开销 | 只能猜测响应容量 |
| `max_wait_ms` | integer | 设置 wait 前了解最大等待毫秒数 | 需硬编码；注意输入 `wait_time` 是秒 |
| `maturity` | map<string, enum> | 诊断：按能力区分成熟程度（保留字段；见下方现状说明） | 无法区分已验证与实验能力 |
| `observation` | object | 汇总 observe 能力说明 | 失去观测配置发现入口 |
| `observation.public_reasoning_default` | boolean | 判断默认是否收集公开推理 | 难以解释推理字段为空；true 也不保证每次有数据 |
| `observation.defaults` | object | 承载默认观测窗口 | 客户端需固定假设窗口 |
| `observation.defaults.top_tools` | integer | 理解工具类别截取数量，当前 3 | 易把截取的类别当作全部工具 |
| `observation.defaults.recent_calls_per_tool` | integer | 理解每类最近调用上限，当前 5 | 易把窗口当成完整历史 |
| `observation.defaults.reasoning_chars` | integer | 理解推理字符窗口，当前 200 | 易把尾部片段当成全文 |

`maturity` 值：`beta_ready | experimental_unverified_runtime`。map 的键为能力名称，不应推断固定键集合。**现状**：生产实现的 `agent_capabilities` 当前始终返回空 map（`{}`）——没有任何能力被分级，该枚举只在类型与测试夹具中出现。字段作为保留的诊断契约存在；消费者不得依赖任何条目，文档也不据此声称某能力“已验证/实验”。

### 4.3 subagents[]

| 字段 | 类型 | 何时使用／存在理由 | 移除影响 |
|---|---|---|---|
| `subagent` | string | 把状态关联到 subagent 路由，如 zcode、dsh、codex、agy | 无法知道能力属于谁 |
| `configured` | boolean | 判断配置是否存在 | 无法区分未配置与已禁用 |
| `enabled` | boolean | 判断配置是否允许使用 | 客户端只能通过失败获知禁用 |
| `spawn_supported` | boolean | 判断此 subagent 配置是否支持启动 | 容易把可 probe 误当作可 spawn |
| `version_mismatch` | object/null | 仅在 expected（dsh 为 daemon-tested 参考版本，其余为 `agents.<agent>.version`）与 observed 均已知且不等时出现；`instruction` 固定为字节精确的 `version mismatch, it may not work as expected` | 客户端无法在状态面看到版本差异；版本差异不阻止启动，仅作提示 |
| `permission_modes` | PermissionMode[] | 选择该 subagent 支持的权限模式 | 只能尝试后报错；全局枚举不代表每个 subagent 都支持 |
| `model_selection` | object | 描述模型选择能力 | 无法按 subagent 选择参数策略 |
| `model_selection.supported` | boolean | 是否应传 spawn.model | 更容易触发不支持模型选择的错误 |
| `model_selection.mode` | enum | `native_only / catalog_token`，说明选择方式；四个 subagent 现均为 `catalog_token`（zcode 为 `provider/model`，dsh 为 `provider:model`，codex 为自身 model id，agy 为 `agy models` 目录中的裸 slug）。`native_only` 仅为保留枚举字面量，当前无 subagent 产出：不支持模型选择时仍发 `catalog_token` 且 `supported:false` | 不清楚应省略还是使用模型 token |
| `effort_selection` | object | 描述推理力度（reasoning effort）选择能力 | 无法按 subagent 选择 effort 参数策略 |
| `effort_selection.supported` | boolean | 是否应传 spawn.effort（随 `spawn_supported` 门） | 更容易触发不支持 effort 的错误 |
| `effort_selection.mode` | enum | `closed_set / passthrough_token`，说明选择方式 | 不清楚应使用闭集值还是有界透传 token |
| `models` | object/null | 模型目录证据的被动投影：仅当该 subagent 曾通过 `status(probe=true)` 或显式 models 调用记录过目录时在场；从未发现 → 字段缺席（不是空占位） | spawn 前无法从状态面发现可用模型 token，只能硬编码或试错 |
| `models.supported` | boolean | 最近一次目录发现是否成功 | 把 degraded 证据误读为可用目录 |
| `models.tokens` | string[] | 可直接填入 spawn `model` 的选择 token（zcode `provider/model`、dsh `provider:model`、codex model id、agy 裸 slug）；`supported=false` 时空数组 | 无法枚举可选模型 |
| `models.source` | string | 证据来源标签（如 `zcode_session_create_settings`、`codex_app_server_model_list`、`dsh_acp_models_list`、`agy_models_list`） | 无法追溯目录出处 |
| `models.version` | string/null | 发现时 runtime 版本（可选） | 目录与版本无法对应 |
| `models.checked_at_ms` | integer | 证据记录时间（epoch 毫秒） | 无法判断目录新旧 |
| `models.reason` | string/null | degraded 时的有界原因：`stale_config_revision`（配置版本已变化）、`auth_required`（codex gateway 要求登录）、`model_catalog_empty`、`transport` 等；成功时缺席 | 无法区分失败方式 |
| `local` | AgentScopeStatus | 查看本地 runtime 检查结论 | 缺少本地可用性依据 |
| `auth` | AgentScopeStatus | 查看认证相关检查结论 | 无法区分认证与安装故障 |
| `hi` | AgentScopeStatus | 查看最小真实交互检查结论 | 缺少端到端就绪证据 |

三个 scope 状态只携带结论；探测证据移至 CLI diagnose。

| 字段 | 类型 | 何时使用／存在理由 | 移除影响 |
|---|---|---|---|
| `state` | ComponentState | 判断本项检查结论 | 无法判断检查是否成功或未知 |

已从 MCP 状态移除、仍可经 CLI diagnose（daemon RPC 视图）获得的操作员诊断字段：`config_revision`（配置版本对照；任务级 provenance 保留在各任务 `input_identity.config_revision`）、`transport_support`（适配器协议名与 probe/spawn 实现细节；MCP 工具面没有 probe 工具，启动 gate 由 `enabled + spawn_supported` 表达）、每个 scope 的 `scope.workspace/home`、`version`、`checked_at_ms`、`reason`，以及顶层 `identity`（daemon/facade artifact 路径与配置模型事实）。

## 5. external_subagent_spawn

### 5.1 输入

| 参数 | 类型／必填与默认 | 什么时候用、为什么有 | 省略行为／移除影响 |
|---|---|---|---|
| `profile` | string；可选 | 引用 profiles/*.json 中定义的全局预设（subagent、permission_mode、model、effort、developer_instructions） | 省略则使用独立参数；指定 profile 时与 subagent、permission_mode、model、effort、developer_instructions 互斥 |
| `subagent` | string；可选 | 选择 subagent，或避免默认配置变化影响路由 | 省略使用 `default_subagent`，未配置则 `subagent_required`；移除后无法逐任务选 subagent |
| `repository` | string；必填 | 指定存在的绝对 workspace 目录，建立执行和写入范围 | 缺少报错；移除后必须设计另一种明确作用域，不能默认为任意目录 |
| `permission_mode` | PermissionMode；默认 `build` | 区分执行、编辑、只读规划等授权模式 | 省略采用 build，不是自动只读；移除后无法逐任务选权限模式 |
| `prompt` | string；必填 | 给出具体任务 | 缺少报错；移除后没有任务指令 |
| `write_manifest` | string[]；默认 `[]` | 需要明确约束可写相对路径时使用 | codex 和 agy 不支持非空清单（创建任务前分别返回 `codex_write_manifest_unsupported` / `agy_write_manifest_unsupported`，agy 无 write-manifest 守卫，显式 `["."]` 同样被拒）；dsh build 接受非空清单，进入 workspace-write 的 manifest-build 组合（仅 `tool-fs` 可写，清单外路径由 write-guard 以 `FS_WRITE_MANIFEST_DENIED` 拒绝），上限 256 条／序列化 64 KiB，显式 `["."]` 走现行 build 组合（此前与任意非空清单同样被拒），plan 仍必须为空；其他 subagent 的非 plan 空清单会采用受保护 workspace scope，并非禁止写入；移除后失去细粒度调用方写入范围 |
| `model` | string；可选 | subagent 支持时指定任务模型；dsh 要求 `provider:model`（按第一个 `:` 分割，model 侧可再含 `:`）；zcode 要求显式 `provider/model`（spawn 请求或具名 profile 携带；裸 token 与省略均在准入阶段以 `validation` 拒绝，`agents.zcode.default_model` 以 `model_selection_unsupported` 拒绝）；agy 要求不含 `:`／`/`／空白的裸 slug（启动时按 `agy models` 目录校验，未知 slug 会响亮失败） | 省略采用 subagent 配置／原生默认（dsh、agy）；zcode 无配置默认与原生兜底（必须显式 `provider/model`）；codex 允许配置 `default_model`，但无原生兜底；移除后失去逐任务模型选择；codex 使用自有模型 ID |
| `effort` | string；可选 | 逐任务指定推理力度；token 先按 trim 处理再校验 | 省略保持各 subagent 现状默认（codex/agy 维持既有 wire 默认，zcode/dsh 不下发任何 effort 字段/调用）；codex 仅接受闭集 `low/medium/high/xhigh/max`（`minimal`/`ultra` 被拒绝），agy 仅接受实测闭集 `low/medium/high/max`，zcode/dsh 接受 1..24 字节 `[a-z0-9_]` 的有界透传 token（支持集运行时才知道，准入不伪造目录）；非法或越界 token 在派发前以 `validation` 拒绝，不产生任务 |
| `developer_instructions` | string；可选 | 逐任务指定开发者指令，语义与 profile 内同名字段一致：codex 走 thread/start 原生 `developerInstructions` 通道（prompt 保持逐字），其余 subagent 在 prompt 前拼接 `Developer Instructions: {di}\n----------\n` 前缀块 | 省略或 trim 后为空等价于未提供（无准入影响）；与 profile 互斥（profile 自带 developer_instructions）；本体上限 1 MiB（spawn 参数与 profile 两个来源同界，也是 codex 原生通道的唯一长度防线），超限以 `validation` 拒绝、不产生任务；拼接通道另受拼接后 prompt 256 KiB 上限约束 |

`PermissionMode = build | edit | plan | yolo`，实际可用组合以 subagent 能力和 admission 为准。Codex 支持四模式：build/edit 映射 workspace-write，plan 映射 read-only，yolo 映射 danger-full-access；全部固定 approvalPolicy=never。DSH 当前支持 build 和严格 plan，不能因为公共枚举有 edit/yolo 就假设可用。agy 仅支持 build（`--mode accept-edits`）与 yolo（`--dangerously-skip-permissions`），plan/edit 在准入阶段以 `agy_permission_mode_unsupported` 拒绝。

dsh 的 `model` 契约：接受 `provider:model`，按字符串中**第一个** `:` 分割，第一个 `:` 之后的全部内容（可再含 `:`）归属 model；两侧不限字符集。缺少 `:`、provider 侧为空（`:m`）、model 侧为空（`p:`）、含 NUL、总长超过 512 字节，都会在派发前以 `validation` 拒绝并给出格式示例，不产生任务；`agents.dsh.default_model` 走同一校验路径。daemon 下发 ACP 前用 serde_json 把两侧重组为字节精确的 `["provider","model"]` 字符串（`session/set_config_option` 的 `value`），不会手工拼接；`input_identity.model` 保存 trim 后的冒号串，`model_source` 语义不变。`subagents models`（daemon RPC `agent_models`）输出层把这种 wire 元组反序列化为「恰好两个字符串的数组」后以 `p:m` 展示，解析失败、非二元组或 provider 侧含 `:` 的条目保留原样。模型是否真的存在于 provider 目录仍由 dsh 在 `session_start` 判定：未知元组以 `-32602` 失败，不发 prompt。

`prompt` 必须非空白、无 NUL，最大 262144 字节。`write_manifest` 不允许重复路径、绝对路径、`..`，或包含 `.git`／`.gitmodules` 路径组件；plan 模式必须为空。dsh 的非空清单另受 256 条／序列化 64 KiB 上限约束，超限以 `validation` 拒绝并携带结构化 `prompt_count=0`（该计数只在结构化字段，不再写进消息文本）；dsh 的 plan + 非空清单仍被拒，但错误码从 daemon 侧 `agent_unsupported` 变为 core 侧 `validation`，同样不产生任务。显式 `["."]` 与空清单派生值走同一现行 build 组合，不再被拒。整个内部 RPC 帧另有上限，因此正文上限不等于完整请求上限。`repository` 名称沿用契约，实际通用准备逻辑要求目录，不应仅因名称就额外假设必须有 `.git`。

### 5.2 输出

| 字段 | 类型 | 什么时候用、为什么有 | 移除影响 |
|---|---|---|---|
| `agent_id` | integer | 保存后用于 wait/send/respond/result/cancel/close/observe | 无法可靠操作刚创建的任务 |
| `status` | string | 获取会话建立后的单一生命周期状态（通常为 running，亦可为建立后已完成/失败/等待输入等状态，不再返回内部 queued/preparing 瞬态） | 必须额外查询才能知道会话建立后状态；属于便利信息 |
| `session_id` | string/null | 获取已建立的目标 subagent 会话 ID | 无法直接识别已建立的底层会话标识 |

spawn 是有意非幂等的：每次成功提交都是新建任务（agent id 冲突或活动 workspace 冲突返回 `conflict` 错误，而不是复用已有任务），因此不再输出提交 disposition 字段。曾经存在的 `submission_disposition`（`created / existing`）的 `existing` 分支没有生产者，已随死表面一并移除。

spawn 标注非幂等；返回超时按变体如实处理：
- 普通超时：任务在建立前耗尽预算，daemon 已通过持久化 stop 栅栏与进程组 SIGKILL 完成确定性终态化（cancelled），不会留下幽灵 running 任务；
- resume 变体：会话已建立、任务正被另一客户端的 resume 驱动且未经取消，调用方可稍后通过 wait/list 继续追踪；
- D 态残余：已持久化栅栏但因 OS 级不可中断休眠等环境极限未完成终态收敛；
- 传输层失败（如断开连接或客户端取消）：任务在 daemon 侧继续推进，调用方可凭 active_agent_id 经 list/wait 继续追踪，不应通过盲目重试产生重复任务。

## 6. external_subagent_wait

### 6.1 输入

| 参数 | 类型／必填与默认 | 什么时候用、为什么有 | 省略行为／移除影响 |
|---|---|---|---|
| `agent_id` | integer 或 integer[]（1–16 个）；必填 | 选择要等待的持久任务；数组形态一次等待多个 subagent（组合等待），推荐并行模式：先逐个 spawn，全部 spawn 完成后再调用一次 `wait([id...])` | 缺少报错；无目标无法等待 |
| `wait_mode` | `all` / `any`；默认 `all` | `all` 等整批；`any` 在任一任务终态时返回，用于滚动补位；标量输入两者行为相同 | 保持原有整批等待 |
| `wait_time` | integer，0–600 秒；默认 290 | 适配调用方超时预算；0 用于立即取快照 | 省略仍可能等 290 秒；移除后客户端不能调整等待预算 |
| `message_id` | string/null；默认无 | 需要一起查看某条 send 消息回执时使用；**仅标量 agent_id 支持**（列表形态同时给出则整体校验拒绝） | 省略不请求该回执；移除后失去按消息关联反馈的入口 |

数组形态按 `wait_mode` 等待全部或任一已知 agent 终态；任一 agent 出现可响应 pending（permission/user_input）时，两种模式都提前返回。共享同一个 `wait_time` deadline。`any` 因终态提前唤醒时返回所有目标的快照，仍运行的项不标记超时；已终态 ID 会立即唤醒，后续等待应移除它们。未知 ID 不构成终态唤醒。数组上限 16 个 id；空数组、元素非 8 位数字、超上限、列表同时携带 `message_id` 均整体校验拒绝。宽容处理集中在返回对象的单一 `error` 键：输入中重复出现的 id 标记 `duplicated`（该 id 本身仍照常等待并返回 wait 内容），格式合法但不存在的 id 标记 `unknown_agent`（不占用等待）；其余 id 不被错误 id 阻塞。

普通进度、消息回执、已响应记录和不可操作类型不提前唤醒。权限请求与用户问题对所有调用方都是可操作的：没有能力握手参数，出现即唤醒。终态结果同样构成提前返回条件。`pending_requests` 投影只含可操作记录、最多 100 条，但唤醒判断扫描完整 pending 集合。取消本次 MCP 等待不等于取消持久任务；取消任务应调用 cancel。

调用方读取完整输出后，按 `outcome` 区分成功与失败；`final_text` 是成功报告或原生失败错误正文，`failure_message` 是有界 ES 诊断。失败时先判断原因再决定继续原任务、重试或请求用户输入，不能把额度/鉴权失败立即排回同一路由。不得在 wrapper 中裁剪诊断或只保留结果开头。

### 6.2 输出

标量 `agent_id` 返回下表的单个 wait 对象。列表返回扁平对象 `{"<agent_id>": <单个 wait 对象>, ..., "error": {"<id>": "duplicated"|"unknown_agent"}}`。每个已知 ID 独立应用下表的省略规则，重复 ID 只等待一次，`error` 仅在存在问题 ID 时出现。列表项共享等待截止时间，均省略 `message_receipt`。

| 字段 | 类型 | 什么时候用、为什么有 | 移除影响 |
|---|---|---|---|
| `task` | PublicTaskHeader（§13.1） | 检查生命周期状态；完整任务信息见独立 `result.task` | 无法从等待响应直接判断任务生命周期 |
| `pending_requests` | PublicPendingRequest[]/省略 | 找出需要 respond 的权限或用户问题；无可操作请求时省略 | 任务等待输入时缺少可操作的请求 ID 和语义 |
| `activity` | PublicActivity/省略 | 查看文本尾部、近期工具频度、未决工具调用、模型活动、有界诊断摘要与遥测可信度 | 难以判断运行中是在工作还是停滞 |
| `result` | PublicResult/null | 内嵌结果，避免再请求首段；`next_offset` 为 null 即已取完全文，否则按其继续分页 | 必须额外调用 result，长结果仍需分页 |
| `timed_out` | boolean | 区分本次等待到期与事件唤醒 | 容易把等待到期误判为任务失败；不等于 status=timed_out |
| `message_receipt` | MessageReceipt/省略 | 关联输入 message_id 的投递反馈；无回执时省略 | 不能获知所发消息的投递状态；不保证模型已经执行消息要求 |

`task`、`timed_out`、`result` 始终保留，非终态 `result=null`。仅当以下条件**全部满足**时省略整个 `activity`，否则原样保留：

- `result.outcome=COMPLETED`、`partial=false`，且 `reason_code` 和 `failure_message` 均无值；
- `diagnostics` 为空、`diagnostics_truncated` 不为 true，且 `telemetry_status=healthy`；
- `model_activity` 缺失或其 `phase=completed`。

嵌入结果 `next_offset=null` 时已取得全部结果，不必重复 result；否则沿 `next_offset` 继续（§13.3）。版本差异见 `status.subagents[].version_mismatch`，失败时也可查看独立 `result` 工具的顶层 `instruction`；`spawn` 和 `wait` 均不返回版本提示。

单项与批量等待统一按 2 MiB 帧预算处理，为增量活动文本预留空间。正常直接返回首页；超预算只降级一次：结果页缩至最多 16 KiB、问题正文至最多 1 KiB，压缩长结构化诊断。缩短的结果仍用 `next_offset` 续读。若仍超限则返回 `oversized`，不消耗活动文本游标；批量调用可减少目标数。

**停滞判断归 host：**daemon 不再做任何自动停滞判定：RUNNING 任务只由封闭集合中的真实来源终态化——自然完成、已发布 runtime 终态、显式 cancel/close、transport frame-limit 故障、lifecycle sink 失败、消息投递或控制响应失败、cancelling drain 与 graceful shutdown、以及 daemon 重启对持久 active 行的收敛。因此一个挂起的任务（例如某条工具调用一直不返回）会一直占用其容量槽位，直到 host 调用 cancel/close、执行显式 cancelling drain，或 daemon graceful shutdown。**注意：普通 drain（cancel_active 默认 false）不取消活跃任务，可能无限等待。** 新执行不再产生 `STALLED_NO_ACTIVITY` reason code；历史持久化的该 reason 仍照常透传（例如 `result.failure_message` 与 `reason_code`）。host 通过 status（RUNNING⇒进程活着）加上本节的 activity 观测（`in_flight_tool_count`/`oldest_in_flight_tool_age_ms` 是否仍有已跟踪调用未返回）自行决定是否 cancel；需要查看最近跑的是哪条指令或调用参数时，调用 observe。in-flight 只证明 subagent 尚未发出该调用的 result 事件，不证明命令子进程在推进；es 不传递工具输出、不探测子进程。

原生 `turn.failed` 的错误在 `final_text` 中以 JSON 完整交付，仅脱敏凭据；原始字段、错误链、stack、detail、非敏感 data 和文本换行保留，不摘要改写。长错误沿既有 `next_offset` 分页读取至 null。`failure_message` 保留有界 ES 诊断和 `cleanup_result`，不能替代原始错误。当前 turn 已提供的错误不会因进程自行退出或清理结果而丢失；`cause_code`、`retryable`、`status_code` 只投影原生提供的值。ES 不据此自动重试任务，也不把退出码当作原始原因。

## 7. external_subagent_observe

`model.streaming` 按 ZCode 的实际生产者合同处理：

| 事件 | ES 消费与归属 |
|---|---|
| `text_delta` | 现有 activity/final-text 投影消费文本；observe 不复制正文 |
| `reasoning_delta` | observe 保留公开 reasoning 尾部 |
| `tool_call` | observe 使用归一化 input 记录工具与参数，按调用身份去重 |
| `tool_input_start/delta/end` | 识别身份与分片形状；参数以最终 tool_call 为准，不将输入生成误计为工具执行，不公开未完成的原始 JSON |
| `start`、`text_start/end`、`reasoning_start/end`、`finish`、`error` | 识别为正常流边界；不重复存储无新增观测内容的标记，模型请求和任务终态仍归现有生命周期事件 |

其他适配器已归一化的 `message_finished/message_done/text_done` 由既有正文完成投影消费；DSH ACP 未提供 input 时保留参数未知及既有不完整能力，不误称丢包。以上正常事件不计 loss。未知 kind、损坏目标事件或实际丢失的数据标记现有 coverage 缺口；非对象工具参数标记未知。无关通知不构成缺口，解析降级不阻断任务。源码参考：ZCode `core/src/runtime/methods/model.ts` 的模型流生产者；`provider_tool_result` 经工具卡生命周期发送，不是 model.streaming kind。

仅在怀疑 subagent 任务无进展循环时使用，不作为健康任务的常规轮询。读取已捕获的公开数据，不启动模型、不执行工具、不自动判定循环或取消。

输入：

| 参数 | 类型／要求 | 使用理由 | 省略／移除影响 |
|---|---|---|---|
| `agent_id` | integer；必填 | 限定读取哪一个任务的观测 | 缺少报错；不能安全地关联观测与任务 |

输出：

| 字段 | 类型／范围 | 什么时候用、为什么有 | 移除影响 |
|---|---|---|---|
| `tools` | array，最多 3 类 | 查看生命周期计数最高的工具类别 | 无工具调用过程可供判断 |
| `tools[].tool_name` | 非空 string | 识别工具类别 | 无法理解调用含义 |
| `tools[].call_count` | integer ≥1 | 理解该任务生命周期内累计调用频度 | 仅见最近窗口，无法判断累计频度；高频本身不证明循环 |
| `tools[].recent_calls` | array，1–5 条 | 查看该类工具最近调用 | 无法检查实际参数或调用差异 |
| `recent_calls[].seq` | integer ≥1 | 比较记录先后 | 缺少事件顺序依据 |
| `recent_calls[].tool_call_id` | 非空 string | 关联同一个工具调用 | 相同参数的不同调用更难区分 |
| `recent_calls[].arguments` | object | 判断是否重复相同输入、是否在探索新路径 | 只有名称无法判断动作是否等价 |
| `recent_calls[].arguments_truncated` | boolean | 判断参数是否完整 | 易把被截断参数误当作完整输入 |
| `recent_calls[].redacted_fields` | integer | 说明字段脱敏数量 | 易把缺失数据误当作没有提供 |
| `recent_calls[].status` | `unknown` / `pending` / `running` / `finished` / `succeeded` / `failed` / `cancelled` | 判断该调用当前阶段与终态：`unknown`=没有原生 phase 证据；`finished`=已结束但无成功/失败证据；`succeeded` 仅来自原生明确事实。字段始终在场，旧客户端可忽略 | 只能靠名称/参数猜测调用是否仍在执行或已失败 |
| `reasoning` | object 或 null | 公开推理尾部的容器；仅在确实观察到公开 summary/thought delta 时出现，否则整个字段为 null | 缺少动作上下文 |
| `reasoning.text` | string，最多 200 Unicode 字符 | 理解最近公开思路 | 判断上下文减少；不含加密内容或私有推理 |
| `reasoning.truncated` | boolean | 提醒只看到了尾部片段 | 易把片段当作完整解释 |
| `reasoning.source` | object/省略 | 实际观察到公开推理时标明原生来源 `{protocol, channel}`（`protocol` 如 `zcode_session`、`dsh_acp_v1`；`channel` 为 `summary`/`thought`）；未观察到时省略。产物是观测证据，不是按 adapter 名称固定的能力声明 | 无法区分推理来自哪条原生公开通道 |
| `coverage` | object | 描述采集完整性 | 无法评估观测证据的局限 |
| `coverage.tool_history_complete` | boolean | 判断工具历史采集是否完整 | 易把未观测到当作没发生；不意味着有限窗口返回所有调用 |
| `coverage.reasoning_complete` | boolean | 判断推理采集覆盖 | 易对缺失片段过度推断 |
| `coverage.dropped_events` | integer | 量化丢弃事件 | 无法衡量证据缺口 |

工具调用详情来自各通道 adapter 已解释的公开事件：DSH 的 `tool_call`/`tool_call_update` 在提供 `rawInput` 时返回真实参数，缺失时返回空参数对象并标记 `arguments_truncated: true`；AGY 的 `tool.updated` started 帧携带工具名与参数；Codex 的受限描述符以单键 `arguments.detail` 呈现并遵循既有截断/脱敏规则。工具历史与推理覆盖按实际能力与实际缺口生成，不按 subagent 名称固定：没有逐调用生命周期能力的来源其 `in_flight_tool_count` 保持 0（表示无跟踪信息，不是“无命令运行”），未观察到公开推理的来源 `reasoning` 为 `null` 且 `coverage` 如实反映缺口。尚未启动或 daemon 重启后缺失活动记录时返回空工具列表与诚实 coverage，不补造历史。`dropped_events` 只统计已知丢弃事件，0 不证明 coverage 完整。完整合同见 [event-model.md](event-model.md)。

不返回工具结果，因而不能据此证明执行成功、文件没有变化或任务失败。是否陷入无进展循环由调用方结合任务上下文判断；重复读取本身不代表循环，服务端不分类也不自动取消。

## 8. external_subagent_list

### 8.1 输入

| 参数 | 类型／要求 | 什么时候用、为什么有 | 省略行为／移除影响 |
|---|---|---|---|
| `repository` | string；业务必填 | 明确查询作用域 | 省略返回 validation；移除会失去当前 daemon 强制的仓库范围契约 |
| `subagent` | string；可选 | 只查询特定 subagent 任务 | 省略不按 subagent 过滤；移除后客户端需自己过滤 |
| `phase` | Phase；可选 | 只找运行中、等待输入、终态等任务 | 省略不按阶段过滤；移除后扩大查询量 |
| `outcome` | Outcome；可选 | 查失败、取消或成功历史 | 省略不按结果过滤；移除后需自行筛选 |
| `cursor` | string；可选 | 使用上一页 next_cursor 获取续页 | 省略取起始页；移除后无法访问超出首批的任务 |
| `limit` | integer，1–100；默认100 | 控制单页大小 | 省略最多100条；移除后只能固定页大小 |

`Phase = QUEUED | PREPARING | RUNNING | WAITING_INPUT | CANCELLING | TERMINAL`。

`Outcome = COMPLETED | FAILED | CANCELLED | TIMED_OUT | RUNTIME_LOST | RESULT_INVALID`。

### 8.2 输出

| 字段 | 类型 | 使用理由 | 移除影响 |
|---|---|---|---|
| `tasks` | object[] | 每项仅含 `agent_id`、`status`（§13.1）和 `subagent`（string/null，取自 `input_identity.subagent`，旧记录缺少该信息时为 null） | 无查询内容 |
| `next_cursor` | string/null | 继续分页；null 表示没有续页 | 无法可靠取下一页；不能用条数猜是否结束 |

## 9. external_subagent_send

发送补充指令，必须指定 `mode: "queue" | "steer"`。 `queue` 可能等当前轮结束才投递，不是立即替换任务；紧急纠正使用受支持的 `steer`，或取消并确认终止后再决定是否替换。旧调用缺少 mode 或值非法均以 `validation` 拒绝，MCP 与 CLI 输入一致。终态任务默认经现有 resume 路径接续（codex `thread/resume`、zcode `session/resume`、agy `--conversation`；dsh 无 ACP 会话重入，保持 `TERMINAL_SEND_UNSUPPORTED` 干净拒绝）；保存请求的 mode，queue/steer 的恢复动作相同（agy 的 steer 仍按适配层返回 `steer_unsupported`）。新接入的 subagent 默认进入接续集合，其 owner 未实现 resume 合同的必须加入 scheduler 的显式排除集。

| 输入参数 | 类型／要求 | 什么时候用、为什么有 | 省略行为／移除影响 |
|---|---|---|---|
| `agent_id` | integer；必填 | 选择消息收件任务 | 缺少报错；无法路由消息 |
| `message_id` | string；可选 | 对同一消息进行重试、关联 wait 回执 | 省略由 daemon 生成；移除后无法在响应丢失时使用调用方已知 ID 去重 |
| `mode` | `queue / steer`；必填 | queue 非破坏投递，steer 立即转向 | 缺失或非法值以 validation 拒绝 |
| `content` | string；必填 | 传递补充指令 | 缺少报错；无法表达消息内容 |

`content` 去掉空白后不能为空、无 NUL、最大16384字节。显式复用 message_id 应保持原任务、mode 和正文不变；冲突可能返回 `MESSAGE_ID_CONFLICT`。省略 ID 后重复调用可能产生多条消息，因此 MCP 标注非幂等。

| 输出字段 | 类型 | 使用理由 | 移除影响 |
|---|---|---|---|
| `message_id` | string | 返回实际使用的 ID，供重试或 wait 查询 | 自动生成的消息无法被后续关联 |
| `disposition` | `queued / delivered / already_delivered / failed` | queued 仅指 es 暂存，原生直写／注入立即返回 delivered；另含重复确认和失败 | 容易把排队成功当作已送达；送达也不代表指令执行完成 |

| subagent | 活跃时 queue | 活跃时 steer |
|---|---|---|
| codex | 并发 turn/start 注入当前 turn，下个步骤边界生效，不中断执行中的命令 | turn/interrupt 边界落定后 turn/start 新 turn |
| zcode | es 暂存，turn 边界投递 | session/stop 后 session/send 新 turn |
| dsh | es 暂存，turn 边界投递 | steer_unsupported |
| agy | stdin 直写 user 事件，原生按序缓冲为后续 turn | steer_unsupported |

steer 优先于尚未投递的 es queue 消息；queue 之间保持 FIFO。空闲 runtime 普通发送；agy 待消费的原生后续输入期间仍保持 RUNNING，不在首轮 result 后回收。`delivered` 表示 runtime 已接收，不表示执行完成；wait 的 `message_receipt.state` 为 `delivered`，字段不是 disposition。

接入新 subagent 时，原生 mid-turn 投递优先于 es 暂存；es 暂存是文档化的标准兜底。codex inject 只接受回显当前 turn id：若检查后、wire 请求前 turn 恰好完成，provider 可能开出新 turn 并回显新 id，消息以 SESSION_SEND_FAILED 记为 Failed。此时内容可能已消费，重发存在重复风险；daemon 不把新 id 当成注入成功，也不开 start_in_flight 或等待新的 turn.started。

## 10. external_subagent_respond

| 输入参数 | 类型／要求 | 什么时候用、为什么有 | 省略行为／移除影响 |
|---|---|---|---|
| `agent_id` | integer；必填 | 限定请求所属任务 | 缺少报错；无法校验任务归属 |
| `request_id` | string；必填 | 指向 wait.pending_requests 中具体交互请求 | 缺少报错；同任务可能有多个请求，不能只靠 agent_id |
| `decision` | `allow / deny / answer`；必填 | 权限请求用 allow/deny，可回答用户问题用 answer | 缺少报错；无明确决定不能响应 |
| `content` | string；answer 时必填，其他情况可省略 | 为用户问题提供实际答案 | answer 省略或仅空白报错；移除后不能表达答案。不要把该字段自行定义成权限审批备注 |

提供的 content 不能为空、无 NUL、最大16384字节；answer 还要求非空白。请求必须可响应，decision 必须符合请求类型；不能凭 `allow` 越过硬性策略。

| 输出字段 | 类型 | 使用理由 | 移除影响 |
|---|---|---|---|
| `disposition` | `responded / already_responded / in_flight` | 处理幂等重试，区分已响应与发送中 | 不清楚是否需要继续等待 |
| `requested_decision` | Decision | 回显调用方决定 | 诊断时缺少策略前输入；调用方本可本地保存 |
| `effective_decision` | Decision | 知道策略后真正采用的决定 | 可能误以为 allow 已实际放行 |
| `policy_overrode` | boolean | 明确告知策略是否覆盖输入 | 需比较 requested/effective 等信息推导；属于便利解释信号 |
| `policy_reason_code` | string/null | 解释覆盖／策略结果 | 无法理解为什么没有采用请求决定 |

此处 request_id 是**待响应交互 ID**；错误结构中的 request_id 通常是 facade 生成的 **RPC 关联 ID**，不可互换。

## 11. external_subagent_cancel 与 external_subagent_close

两个工具均输入 `{ "agent_id": 12345678 }`，成功输出 `{ "task": PublicTaskHeader }`（仅 `agent_id`、`status`）。

| 工具／字段 | 要求／类型 | 什么时候用、为什么有 | 省略／移除影响 |
|---|---|---|---|
| cancel 输入 `agent_id` | integer；必填 | 需要中止任务时指定目标 | 缺少报错；无法确定取消哪个任务 |
| cancel 输出 `task` | PublicTaskHeader | 判断取消是否生效（status=cancelling/cancelled） | 无法从本次返回判断取消进展，需额外查询 |
| close 输入 `agent_id` | integer；必填 | 用完任务或需要关闭运行资源时指定目标 | 缺少报错；无法确定回收目标 |
| close 输出 `task` | PublicTaskHeader | 确认关闭事实（status=closed） | 无法确认关闭是否完成 |

cancel 不删除历史；close 也保留历史。close 之后的存储结果仍可用 result 读取。两个工具都标记幂等和破坏性。

## 12. external_subagent_result

| 输入参数 | 类型／要求 | 什么时候用、为什么有 | 省略行为／移除影响 |
|---|---|---|---|
| `agent_id` | integer；必填 | 选择任务 | 缺少报错；无目标 |
| `offset` | integer ≥0；默认0 | 以 next_offset 继续读取 | 省略重取首页；移除后不能连续取全文 |
| `limit` | integer，1–262144字节；默认262144 | 控制响应页大小 | 省略用最大页；移除后客户端失去页大小控制 |

offset 是 UTF-8 **字节偏移**，须是合法字符边界；使用服务端 next_offset，不要按字符数或固定 limit 自行累加。limit 太小无法容纳下一个完整字符时可能报校验错误。问题正文不再经 result 分页：wait 的 pending_requests 已内嵌完整问题（超长问题以 truncated 标记截断）。

| 输出字段 | 类型 | 使用理由 | 移除影响 |
|---|---|---|---|
| `task` | PublicTask | 与读取的文本一起获得任务生命周期 | 单凭 null result 无法判断任务所处阶段 |
| `result` | PublicResult/null | 终态文本；非终态为 null | 无法取得任务产物正文 |
| `instruction` | string/省略 | 仅在失败终态（`FAILED`、`RUNTIME_LOST`、`RESULT_INVALID`）且版本不匹配时携带 `version mismatch, it may not work as expected`；与 `task`、`result` 同级 | 分页读取结果的调用方无法从结果面获知版本不匹配提示 |

## 13. 复用输出结构

### 13.1 PublicTask

仅独立 `result` 工具的 `task` 返回完整 PublicTask，非终态也可读取。

| 字段 | 类型 | 什么时候用、为什么有 | 移除影响 |
|---|---|---|---|
| `agent_id` | integer | 确认快照所属任务，特别是列表与并发返回 | 无法把快照可靠关联到操作目标 |
| `status` | string，单一状态机 | 判断任务生命周期位置与终态类别 | 只能靠多次查询拼凑状态 |
| `session_id` | string/null | 诊断：关联宿主会话 | 难以把任务与宿主会话对齐 |
| `input_identity` | InputIdentity | 诊断：追溯任务接纳时配置与执行范围 | 只能看当前系统配置，无法解释历史任务 |

`status` 是折叠后的单一状态：`queued / preparing / running / waiting_input / cancelling`（非终态）与 `completed / failed / cancelled / timed_out / runtime_lost / result_invalid`（终态）及 `closed`（close 之后，含回收）。任务头不含原因细码；如有，见结果页的 `reason_code`。status 在输出类型中是 string，而非强制枚举。

**PublicTaskHeader**（`wait`、`cancel`、`close`）：仅 `{ agent_id, status }`。`list.tasks[]` 在此基础上增加 `subagent`。需要 `session_id` 可读 `spawn` 或独立 `result.task`；完整 `input_identity` 只在后者中返回。

### 13.2 InputIdentity

当前投影通常生成对象，各字段可为 null；旧数据可能缺少 admission 信息。

| 字段 | 类型 | 什么时候用、为什么有 | 移除影响 |
|---|---|---|---|
| `subagent` | string/null | 追溯接纳该任务的 subagent | 无法区分不同上游执行来源 |
| `config_revision` | integer/null | 对照提交时配置版本 | 当前配置变化后无法解释旧任务 |
| `adapter_version` | string/null | 排查适配器版本行为差异 | 缺少适配器证据 |
| `model` | string/null | 查看已记录模型选择；null 不应猜测为某个模型 | 无法追溯已知模型选择 |
| `model_source` | string/null | 区分模型信息来源 | 容易把默认配置当作实测确认 |
| `effort` | string/null | 查看已接纳的推理力度选择；null 表示任务未显式指定（与其余字段一致，显式序列化为 null 而非省略） | 无法追溯已知 effort 选择 |
| `workspace_path` | string/null | 核对实际工作目录 | 难以确定执行位置 |
| `permission_mode` | string/null | 追溯任务采用权限模式 | 无法解释读写限制来源 |

### 13.3 PublicResult 与 PublicQuestion

`wait` 内嵌页与独立 `result` 的结果页共用下表。每页始终包含 `outcome`、`final_text`、`partial`、`next_offset`（末页为 null）。仅在 `offset=0` 且 `next_offset=null` 时省略 `offset` 和 `total_bytes`；多页结果的首页、续页及末页均保留两者。

| 结构／字段 | 类型 | 什么时候用、为什么有 | 移除影响 |
|---|---|---|---|
| Result.`outcome` | Outcome | 独立消费结果页时判断任务成功与否 | 需依赖外层 task；属于随结果携带的冗余上下文 |
| Result.`final_text` | string | 当前页结果正文；原生 turn 失败时为完整脱敏错误 JSON 的当前页 | 没有报告或原始错误内容 |
| Result.`partial` | boolean | 标识任务产物本身是否不完整 | 可能把中断后的片段当完整任务产物 |
| Question.`text` | string | 问题正文（完整内嵌，最多16KiB） | 无法作出有上下文的回答 |
| Question.`truncated` | boolean | 标识问题是否超出内嵌上限 | 易把截断问题当完整题目 |
| Result 的 `offset` | integer/省略 | 识别本页字节起点，避免拼接错位 | 难以检测重复／错页 |
| Result 的 `total_bytes` | integer/省略 | 知道全文长度、检查累计读取量 | 失去长度校验和进度信息；仍可用 next_offset 翻页 |
| Result 的 `next_offset` | integer/null | 获取下一页的合法字节起点；为 null 即表示已取完全文 | 无法可靠按服务端分页继续，尤其涉及 UTF-8 边界 |
| Result 的 `reason_code` | string/省略 | 任务终态的机器可读原因（如 dsh 模型选择被拒为 `MODEL_REJECTED`）；没有特定原因时省略（成功的 completed 任务、旧的无终态行结果，或仅有历史占位原因的记录） | 调用方只能依赖人类可读的 final_text 判断失败类别 |
| Result 的 `failure_message` | string/省略 | 失败终态的有界结构化诊断（通常为单行 JSON；早期 fail_claim 行可能为纯文本，按不透明有界字符串防御性解析）；非失败或无持久化细节时省略 | 调用方需回退到 daemon 日志或 sqlite 才能定位失败 |

`partial` 与分页完成是两个维度：可能 `partial=true` 且 `next_offset=null`，表示已取完一个不完整任务产物的全部文本。PublicQuestion 只出现在 wait 的 pending_requests 里且无分页契约——wait 是问题正文的唯一获取面。当整个 wait 响应逼近 2MiB 帧上限时，服务端会把内嵌问题降级为更短的有界前缀并保持 `truncated=true`（成功返回时保留 request_id）；`truncated` 因此表示“文本不完整”，不承诺 16KiB 全长。

### 13.4 PublicPendingRequest

投影只包含可操作（仍 pending 且类型可响应）的记录；已响应／发送中／不支持类型不出现在列表中。

| 字段 | 类型 | 什么时候用、为什么有 | 移除影响 |
|---|---|---|---|
| `request_id` | string | 响应特定请求 | 无法精确 respond |
| `kind` | `permission / user_input` | 选择审批（allow/deny）或回答（answer+content） | 容易把用户问题当权限决定 |
| `tool_name` | string/null | 权限审批时识别触发工具 | 缺少具体动作来源 |
| `operation` | `read / write / command / network / git_ref_mutation / user_input / unknown` | 从语义上理解请求操作 | 必须猜工具名或解析摘要 |
| `summary` | string/null | 权限请求的单行概要；user_input 请求恒为 null——问题正文已由 `question` 完整内嵌，不再重复其前缀 | 权限请求可读性下降 |
| `question` | PublicQuestion/null | 用户问题的完整内嵌正文 | 需额外请求才能了解题目 |

### 13.5 PublicActivity

这些是诊断事实，不是自动检测循环、成功或失败的结论。任务生命周期状态在 `task.status`，不在此处重复。

| 字段 | 类型 | 什么时候用、为什么有 | 移除影响 |
|---|---|---|---|
| `latest_text_tail` | string | 增量投递：仅返回自上次任意 wait 之后新增的公开文本；空串表示无新增。每个字节最多经 wait 投递一次（后到的 wait 只见新内容）；终态响应里与内嵌 result 页逐字节重复的后缀会被剥除，不重复传输 | 缺少人可读活动线索 |
| `latest_text_truncated` | boolean | 为 true 表示本次返回相对上次投递存在缺口：尚未投递的字节已滚出 8 KiB 窗口，本次返回退化为整个窗口 | 易把片段当完整输出 |
| `tool_calls_last_60s` | integer | 最近60秒内所有工具的发起计数，来源为该通道已解释的公开工具事件；没有逐调用生命周期的来源只统计其真正提供的发起事实，错过开始的完成回填按完成通知接收时间计入窗口，发起可能早于窗口 | 看不出近期是否有工具活动 |
| `in_flight_tool_count` | integer | 已跟踪的未决工具调用数：原生 scheduled **或** started 起算，result/错误/权限落定移除，turn 完成或失败清零；没有逐调用生命周期能力的来源恒为 0——0 表示无跟踪信息而非"无命令运行"；无快照（daemon 重启后）为 0 | 无法判断是否仍有已跟踪的工具调用尚未返回 |
| `oldest_in_flight_tool_age_ms` | integer/null | 最久的未决工具调用自首次插入起算的毫秒数；无未决调用、无快照或来源不提供逐调用生命周期时为 null | 无法判断那条未决调用已未返回多久 |
| `last_activity_age_ms` | integer/null | 最近一次被采纳活动事件距快照的毫秒数；直接透出已有快照，尚无活动时为 null | 看不出活动新鲜程度 |
| `model_request_active` | boolean | 直接透出已有快照中的模型请求活跃状态；无快照时为 false | 无法区分等待模型与其他阶段 |
| `model_activity` | object/省略 | 仅当 native 来源确实提供模型活动事实时出现：`request_id`（可选）、原生 `phase`（`started/completed/failed/retry_scheduled/stream_stalled`）与已提供的 `retry` 详情（`will_retry`/`retryable`/`attempt`/`max_attempts`/`next_attempt`/`delay_ms`/`reset_at`，缺项省略）。不生成等待时间或尝试数；重试等待不是降级，也不触发 ES 自动重试。并发请求时表示最近一条原生事实（自带 request_id），整体活跃度看 `model_request_active` | 只能靠 `model_request_active` 判断，无法区分正常重试等待与没有有效模型活动 |
| `diagnostics` | array，最多 32 条 | 共同状态保留的已脱敏异常摘要（去重后的原生输入）：`source`（原生协议）、`reason`（受控处置原因：unknown_semantics/malformed/truncated/dropped/permission_denied/auxiliary_terminal/retention_limit/summary_limit；AGY 成功 result 的 denied_actions 记一条 permission_denied，拒绝不是丢包，不改变 outcome）、`impact`（`{scope:"known",dimensions:[...]}` 或 `{scope:"unknown"}`）、`discriminator`（安全 method/type token，不含 payload）、`count`（去重后的原生输入次数）、`last_observed_at`（epoch 毫秒）。空数组表示没有已知异常，不是完整性的证明；重复 wait 只读取同一份保留摘要，不重算、不重新持久化、不增加计数 | 只能看到 `telemetry_status=degraded`，无法知道哪条关联受损、原因、影响维度与次数；unknown-impact 异常可能完全不可见 |
| `diagnostics_truncated` | boolean | 为 true 表示摘要达到上限，超出条目折叠进 `summary_limit` 记录 | 易把有界摘要当作完整异常历史 |
| `telemetry_status` | `healthy / degraded / unavailable` | 判断其他遥测字段是否可靠；与 `diagnostics` 独立，degraded 不保证一定有条目 | “没有观测”容易被误判为“没有活动” |

计数不能证明产生了有效任务进展。逐工具调用参数、reasoning 尾部与覆盖率缺口不在 wait 中传输：需要这些深度诊断时调用 observe（见 §7）。

### 13.6 MessageReceipt

| 字段 | 类型 | 什么时候用、为什么有 | 移除影响 |
|---|---|---|---|
| `message_id` | string | 确认回执对应哪条消息 | 无法关联发送行为 |
| `state` | string | 查看持久化投递状态 | 无法判断排队／交付过程；公开类型不是固定 enum |
| `failure_code` | string/null | 诊断消息投递失败 | 只能知道失败但不知道原因 |

## 14. 所有工具的公共错误结构

```json
{
  "error": {
    "code": "not_found",
    "message": "agent task was not found",
    "component": "daemon",
    "operation": "result",
    "request_id": "subagent-mcp-12",
    "agent_id": 12345678,
    "native_error": {
      "truncated": false,
      "total_bytes": 812,
      "limit_bytes": 1048576,
      "original": { "message": "native failure text", "code": "rate_limit" }
    }
  }
}
```

| 字段 | 类型／是否出现 | 什么时候用、为什么有 | 移除影响 |
|---|---|---|---|
| `error` | object，业务失败时 | 将失败与成功结构分开 | 客户端无法按公共错误契约解析 |
| `error.code` | string，必有 | 程序分类故障、决定是否重试／修正输入 | 只能解析自然语言，行为不稳定 |
| `error.message` | string，必有 | 给人看的公开错误解释 | 可读性和排障能力下降 |
| `error.component` | string/省略 | 诊断 facade、daemon、daemon_transport 等层次 | 难以定位失败边界 |
| `error.operation` | string/省略 | 诊断哪种操作失败 | 多操作日志难以关联 |
| `error.request_id` | string/省略 | 关联 facade 发起的 RPC 请求 | 无法从错误定位具体 RPC；不是待回答问题的 ID |
| `error.agent_id` | integer/省略 | 关联任务或冲突的活动任务 | 难以查找受影响任务 |
| `error.prompt_count` | integer/省略 | subagent 路由／能力拒绝及 Validation/Malformed 准入拒绝时记录0，说明未送出 prompt | 缺少拒绝发生在模型调用前的显式证据；不是通用 token 计费统计 |
| `error.native_error` | object/省略 | 同步原生控制失败的完整脱敏原件：`original` 为权威值，`projection` 仅含原生明确语义；`truncated=true` 时 `original` 为 null 并报告 `total_bytes`/`limit_bytes`（硬上限 1 MiB）。ES 自己的 code/message 仍描述本层操作 | 调用方只能拿到 ES 摘要，无法获得原生错误原文与错误链 |

当前公开映射的错误码：

```text
validation, subagent_required, subagent_unknown, agent_disabled,
agent_unsupported, steer_unsupported, model_selection_unsupported, codex_write_manifest_unsupported,
agy_write_manifest_unsupported, agy_permission_mode_unsupported,
oversized, protocol_error, not_found, conflict, runtime_command_failed,
timeout, runtime_lost, result_invalid, persistence, internal,
unavailable, daemon_unavailable
```

`conflict` 的 message 可为 `MESSAGE_ID_CONFLICT` 或通用 `durable state conflict`。结构化 message 可能是有意收敛后的说明，文本 content 可能包含有界校验细节；不要假设两者完全相同。错误不保证都能附带 operation、request_id、agent_id 或 native_error，例如在请求派发前失败或本地校验失败时；`native_error` 只出现在仍持有完整脱敏原件的同步原生控制失败上。CLI 的错误信封（`stderr` 中的 `{ok:false,error:{...}}`）同样透传 `native_error`。

dsh 的 build + 非空 `write_manifest` 已不再出现在错误表中：清单在上限内（≤256 条且序列化 ≤64 KiB）即放行进入 manifest-build 组合，显式 `["."]` 走现行 build 组合；只有超上限或 plan + 非空清单才拒绝，且都以 `validation` 返回（plan + 非空清单此前由 daemon 侧报 `agent_unsupported`，现由 core 以 `validation` 拒绝并同样不产生任务）；`agent_unsupported` 继续描述 dsh 的 edit/yolo 等未证明模式。

## 15. 调用示例与字段取舍

以下为工具 arguments 示例。路径需替换成真实目录，后续 ID 必须使用实际返回值。

```json
{
  "subagent": "dsh",
  "repository": "/absolute/path/to/project",
  "permission_mode": "plan",
  "prompt": "阅读代码并解释入口，不修改文件。"
}
```

将其交给 `external_subagent_spawn`，保存返回 agent_id，再调用 wait：

```json
{ "agent_id": 12345678, "wait_time": 30 }
```

出现可回答问题时，问题正文已完整内嵌在 wait 返回的 `pending_requests[].question` 中，直接 respond：

```json
{
  "agent_id": 12345678,
  "request_id": "request-from-wait",
  "decision": "answer",
  "content": "只分析启动流程。"
}
```

继续 wait，结果完整后调用 close；若结果未完整则用 result 分页。

**并行多 subagent 模式**：先逐个 spawn 全部 subagent，全部 spawn 完成后再调用一次 wait 并传入全部 id：

```json
{ "agent_id": [12345678, 23456789, 34567890], "wait_time": 120 }
```

返回扁平键控：`{"12345678": {…单 wait 对象…}, "34567890": {…}, "error": {"23456789": "unknown_agent"}}`。任一 agent 提问即整体返回，respond 后再次 `wait([...])` 续等；全部终态时每元素内嵌结果首页。重复出现在输入中的 id（如 `[12345678, 12345678]`）照常等待并在自己的键下返回内容，重复仅在 `error` 中标记一次：`"error": {"12345678": "duplicated"}`。

设计精简时，可以区别以下情况，而不把所有字段都视为不可删除：

| 类别 | 示例 | 精简需要保留的语义 |
|---|---|---|
| 路由／任务必需 | agent_id、repository、prompt、交互 request_id | 必须有等价方式确定目标、范围和任务内容 |
| 有界传输必需 | offset、next_offset、cursor、正文页 | 必须仍能恢复全部长文本和长列表 |
| 权限／正确性解释 | permission_mode、write_manifest、effective_decision、coverage | 必须避免扩大授权或对缺失证据作错误判断 |
| 可推导／便利 | requested_decision；已精简的先例有 wait/result 页的 `complete`（由 `next_offset=null` 表达）、wait 的 `result_available`（由 `result` 是否为 null 表达）与 wait 的 `instruction`（由结构化字段与工具描述承载） | 可精简，但需迁移消费者并明确替代计算／调用 |
| 诊断 | identity、config_revision、活动时间、各类计数 | 不一定阻止执行，但会降低排障和可追溯性 |

本文只说明现有接口及其设计代价，不修改协议。后续修改参数时，应同步 Rust 输入／输出及 handler、静态契约、相关回归测试和本文；以实际行为为准处理 schema 与运行时校验差异。

### 5.x Profiles 已知限制（接受的残余）

CLI `profile list`/`profile show` 与 daemon 的 JSON 身份判定在以下**手工构造的极端输入**上可能分歧（正常业务不可达；spawn 一律由 daemon 权威校验，不影响任务正确性）：

- 数值 one-ulp 边界：`1.7976931348623158e308` 附近 serde_json（默认非 `float_roundtrip` 累加器）与 JS 正确舍入存在一 Ulp 分叉，可能影响该文件的 CLI owner 判定；
- 值级字段校验（如 `permission_mode` 枚举值、model/effort token 合法性）由 daemon 在 spawn 时拒绝并返回带文件诊断与可用名单的错误，CLI list 可能仍展示该 profile 名；
- profiles 目录路径含重复分隔符（`a//b`）时 CLI 展示字符串与 daemon 不同（`a//profiles` vs `a/profiles`），指向同一目录；
- 可用名列表排序为 UTF-16 码元序，与 daemon 的字节序在增补平面字符与 BMP 混排时顺序不同（仅展示顺序）；
- MCP 出口对 profile 错误消息无独立的 512 字节限制，保真上限为 RPC 响应帧上限（2 MiB）。

同 workspace 的不同 actor 可以同时接纳与恢复；调用方分配协作范围，ES 不提供目录互斥。公开 observation 按受支持事件乐观解析，不校验 runtime 文件路径或 hash；没有事件时返回空观测，丢失/不兼容事件由 coverage 的完整性与 dropped_events 如实反映，实际调用错误按原错误合同返回。
