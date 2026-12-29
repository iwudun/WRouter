//! i18n 稳定 ID 枚举（编译期双语穷尽；生成物自 P10 起手工维护）。
//!
//! 只保留被 `desktop/src` 实际引用的词条；新增文案四步：枚举 → zh.rs → en.rs → `ALL`。
//! 不得手改文案值以外的语义；禁止新增自动哈希后缀名（需按语境取语义名）。

#[rustfmt::skip]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TextKey {
    /// "About WRouter"
    AboutWRouter,
    /// "Above tokens"
    AboveTokens,
    /// "Access"
    Access,
    /// "账号"
    Account,
    /// "Activity"
    Activity,
    /// "Add"
    Add,
    /// "Add API key"
    AddAPIKey,
    /// "Add at least one API key before detecting protocols."
    AddAtLeastOneAPIKeyBeforeDetectingProtocols,
    /// "Add at least one model before detecting protocols."
    AddAtLeastOneModelBeforeDetectingProtocols,
    /// "Added"
    Added,
    /// "Add endpoint to compare"
    AddEndpointToCompare,
    /// "Add header"
    AddHeader,
    /// "Add key"
    AddKey,
    /// "Add model"
    AddModel,
    /// "Add model group"
    AddModelGroup,
    /// "Add model providers"
    AddModelProviders,
    /// "Add provider"
    AddProvider,
    /// "Add proxy"
    AddProxy,
    /// "Addresses probed when checking proxy availability. Custom targets are saved with the configuration."
    AddressesProbedWhenCheckingProxyAvailabilityCustomTargetsAreSave,
    /// "Address source"
    AddressSource,
    /// "Add Routing Key"
    AddRoutingKey,
    /// "Add tier"
    AddTier,
    /// "Advanced settings"
    AdvancedSettings,
    /// "Aggregate model"
    AggregateModel,
    /// "All"
    All,
    /// "All clients"
    AllClients,
    /// "全部密钥"
    AllKeys,
    /// "All models" / "全部模型"
    AllModels,
    /// "All request modes"
    AllRequestModes,
    /// "All sources"
    AllSources,
    /// "All statuses"
    AllStatuses,
    /// "Allow inbound TCP in the host firewall (private network)."
    AllowInboundTCPInTheHostFirewallPrivateNetwork,
    /// "Allow external access"
    AllowExternalAccess,
    /// "Allowed IPs"
    AllowedIps,
    /// "Allowed IPs hint"
    AllowedIpsHint,
    /// "Allowed IPs invalid"
    AllowedIpsInvalid,
    /// "全部上报输出 Token ÷ 请求总耗时；含首字、思考等待、排队与代理。仅成功行。"
    AllReportedOutputTokensTotalRequestTimeIncludingFirstTokenThinki,
    /// "全部角色"
    AllRoles,
    /// "All routing keys"
    AllRoutingKeys,
    /// "All time"
    AllTime,
    /// "答案首字"
    AnswerTTFT,
    /// "Anthropic"
    Anthropic,
    /// "Anthropic compatible"
    AnthropicCompatible,
    /// "API key"
    APIKey,
    /// "API key actions"
    APIKeyActions,
    /// "Appearance & display"
    AppearanceAndDisplay,
    /// "Apply address"
    ApplyAddress,
    /// "Apply and save"
    ApplyAndSave,
    /// "Area chart"
    AreaChart,
    /// "At most 12 custom check targets."
    AtMost12CustomCheckTargets,
    /// "Attempt" / "尝试"
    Attempt,
    /// "Attempt duration"
    AttemptDuration,
    /// "尝试 ID"
    AttemptID,
    /// "Audio"
    Audio,
    /// "Auto"
    Auto,
    /// "Model protocol binding hint"
    AutoMatchTheClientProtocolASelectedProtocolTakesPriorityAndUsesI,
    /// "Decision protocol binding hint"
    AutoPreferTheDecisionEndpointMatchingTheClientShapeThenTryTheSib,
    /// "Auto (recommended)"
    AutoRecommendedExternalAddress,
    /// "Auto-select fastest"
    AutoSelectFastest,
    /// "Available"
    Available,
    /// "Available models"
    AvailableModels,
    /// "extra.json#BackendExited"
    BackendExited,
    /// "extra.json#BackendExitTimedOut"
    BackendExitTimedOut,
    /// "extra.json#BackendNotResponding"
    BackendNotResponding,
    /// "extra.json#BackendUnreachableHint"
    BackendUnreachableHint,
    /// "Back to app"
    BackToApp,
    /// "返回调用日志"
    BackToCallLogs,
    /// "Bar chart"
    BarChart,
    /// "Base mode"
    Base,
    /// "Base compatibility"
    BaseCompatibility,
    /// "Basic info"
    BasicInfo,
    /// "Billable input"
    BillableInput,
    /// "body"
    Body,
    /// "Built-in"
    BuiltIn,
    /// "Built-in preset"
    BuiltInPreset,
    /// "Cache"
    Cache,
    /// "Cache affinity"
    CacheAffinity,
    /// "Cached read tokens divided by protocol-aware prompt tokens in the selected range"
    CachedReadTokensDividedByProtocolAwarePromptTokensInTheSelectedR,
    /// "Cached tokens"
    CachedTokens,
    /// "Cache hit rate" / "缓存命中率"
    CacheHitRate,
    /// "缓存率"
    CacheHitRateColumn,
    /// "缓存读取" / "Cache read"
    CacheRead,
    /// "缓存读"
    CacheReadShort,
    /// "Cache read price"
    CacheReadPrice,
    /// "Cache write"
    CacheWrite,
    /// "缓存写"
    CacheWriteShort,
    /// "Cache write price"
    CacheWritePrice,
    /// "Call log page size"
    CallLogPageSize,
    /// "Calls"
    Calls,
    /// "Cancel"
    Cancel,
    /// "Canceled"
    Canceled,
    /// "Caller IP"
    CallerIp,
    /// "字符数"
    Characters,
    /// "Chat"
    Chat,
    /// "Check Availability"
    CheckAvailability,
    /// "Check for Updates"
    CheckForUpdates,
    /// "Checking"
    CheckingForUpdates,
    /// "Check pricing fields"
    CheckPricingFields,
    /// "Check results"
    CheckResults,
    /// "Check targets"
    CheckTargets,
    /// "Choose the external gateway address shown on Quickstart. Switching only changes what is shown; the gateway still listens on all interfaces (0.0.0.0)."
    ChooseTheExternalAddressShownOnQuickstartTheGatewayStillListensOnAllInterfaces,
    /// "Clamped"
    Clamped,
    /// "Clear"
    Clear,
    /// "Clear all"
    ClearAll,
    /// "Clear cooldown"
    ClearCooldown,
    /// "Clear filters"
    ClearFilters,
    /// "Clear selection"
    ClearSelection,
    /// "Click Add to create one"
    ClickAddToCreateOne,
    /// "Client"
    Client,
    /// "Client fingerprint"
    ClientFingerprint,
    /// "Client fingerprint hint"
    ClientFingerprintHint,
    /// "Client performance rankings are not available yet."
    ClientPerformanceRankingsAreNotAvailableYet,
    /// "Clients"
    Clients,
    /// "Clients are identified by the User-Agent product name, so different versions of the same client are merged into one entry."
    ClientsAreIdentifiedByTheUserAgentProductNameSoDifferentVersions,
    /// "Clients calling this aggregate name will stop resolving."
    ClientsCallingThisAggregateNameWillStopResolving,
    /// "Clients call this aggregate as WRouter/<name>; it resolves to the target models below."
    ClientsCallThisAggregateAsWRouterNameItResolvesToTheTargetModels,
    /// "Close"
    Close,
    /// "Close dialog"
    CloseDialog,
    /// "Close fullscreen JSON viewer"
    CloseFullscreenJSONViewer,
    /// "Closing the window stops the backend service as well."
    ClosingTheWindowStopsTheBackendServiceAsWell,
    /// "CNY"
    CNY,
    /// "CNY per 1M"
    CNY1M,
    /// "Collapse" / "收起"
    Collapse,
    /// "全部折叠"
    CollapseAll,
    /// "Combine models from multiple providers behind one callable name."
    CombineModelsFromMultipleProvidersBehindOneCallableName,
    /// "Completed" / "已完成"
    Completed,
    /// "Full mode hint"
    CompleteURLCalledAsIsClickToSwitchToBase,
    /// "extra.json#ConfigDirectory"
    ConfigDirectory,
    /// "extra.json#ConfigLoadFailed"
    ConfigLoadFailed,
    /// "Configuration is required for this option."
    ConfigNotLoadedHint,
    /// "Configure proxies in Settings"
    ConfigureProxiesInSettings,
    /// "Confirm"
    Confirm,
    /// "Confirm all models"
    ConfirmAllModels,
    /// "Confirm decision endpoint all models"
    ConfirmDecisionEndpointAllModels,
    /// "内容预览"
    ContentPreview,
    /// "内容目录"
    Contents,
    /// "内容跨度"
    ContentSpan,
    /// "Context window"
    ContextWindow,
    /// "Control which client identity is sent to the upstream provider."
    ControlWhichClientIdentityIsSentToTheUpstreamProvider,
    /// "对话阅览"
    Conversation,
    /// "转换链路"
    ConversionChain,
    /// "转换诊断"
    ConversionDiagnostics,
    /// "Cooldown cleared"
    CooldownCleared,
    /// "Cooling down"
    CoolingDown,
    /// "Copied" / "已复制"
    Copied,
    /// "Copied routing key"
    CopiedRoutingKey,
    /// "Copy" / "复制"
    Copy,
    /// "Copy a provider/model name below into the client model field."
    CopyAProviderModelNameBelowIntoTheClientModelField,
    /// "复制参数"
    CopyArgs,
    /// "Copy a routing key below and use it as the client API key."
    CopyARoutingKeyBelowAndUseItAsTheClientAPIKey,
    /// "Copy endpoint"
    CopyEndpoint,
    /// "extra.json#CopyFailed"
    CopyFailed,
    /// "Copy firewall command"
    CopyFirewallCommand,
    /// "Copy model name"
    CopyModelName,
    /// "复制非流式变体"
    CopyNonStreamingVariant,
    /// "Copy request ID"
    CopyRequestID,
    /// "Copy routing key"
    CopyRoutingKey,
    /// "Copy the gateway address and protocol endpoints into your client."
    CopyTheGatewayAddressAndProtocolEndpointsIntoYourClient,
    /// "Cost" / "成本"
    Cost,
    /// "Cost metric"
    CostColumn,
    /// "费用与结果"
    CostAndResult,
    /// "Cost display"
    CostDisplay,
    /// "Cost quota"
    CostQuota,
    /// "Create a routing key"
    CreateARoutingKey,
    /// "Created"
    Created,
    /// "Cumulative usage within the log retention period. With a quota set, shows used / limit for the statistics window."
    CumulativeUsageWithinTheLogRetentionPeriodWithAQuotaSetShowsUsed,
    /// "Currency"
    Currency,
    /// "Current fixed"
    CurrentFixed,
    /// "Custom"
    Custom,
    /// "Custom add"
    CustomAdd,
    /// "Custom proxies"
    CustomProxies,
    /// "Custom proxy management"
    CustomProxyManagement,
    /// "Custom request headers"
    CustomRequestHeaders,
    /// "Custom request headers hint"
    CustomRequestHeadersHint,
    /// "extra.json#DataDirectory"
    DataDirectory,
    /// "Data overview"
    DataOverview,
    /// "Day summary"
    DaySummary,
    /// "Decision"
    Decision,
    /// "Decision detection only updates configured endpoints."
    DecisionDetectionOnlyUpdatesConfiguredEndpoints,
    /// "Decision endpoints serve all models"
    DecisionEndpointsServeAllModels,
    /// "Decision protocol binding"
    DecisionProtocolBinding,
    /// "Model capabilities hint"
    DeclarativeOnlyVisionIsDerivedFromTheImageInputType,
    /// "Decode"
    Decode,
    /// "解码/输出速度"
    DecodeOutputSpeed,
    /// "解码速度"
    DecodeSpeed,
    /// "解码速度 = 可见 Token ÷ 解码窗口实测时长（隐藏思考行用答案流）；输出速度 = 全部输出 Token ÷ 请求总耗时。仅成功行。"
    DecodeVisibleTokensMeasuredDecodeWindowAnswerFlowWhenReasoningIs,
    /// "Default"
    Default,
    /// "Default endpoint address"
    DefaultEndpointAddress,
    /// "Default endpoint always serves all models."
    DefaultEndpointAlwaysServesAllModels,
    /// "Default proxy configuration"
    DefaultProxyConfiguration,
    /// "Default proxy policy"
    DefaultProxyPolicy,
    /// "Delete"
    Delete,
    /// "Delete API key"
    DeleteAPIKey,
    /// "Delete model group"
    DeleteModelGroup,
    /// "Delete Provider"
    DeleteProvider,
    /// "Delete proxy"
    DeleteProxy,
    /// "Delete Routing Key"
    DeleteRoutingKey,
    /// "Delete this API key from the provider?"
    DeleteThisAPIKeyFromTheProvider,
    /// "Delete this model group from the configuration?"
    DeleteThisModelGroupFromTheConfiguration,
    /// "Delete this provider from the configuration?"
    DeleteThisProviderFromTheConfiguration,
    /// "Delete this proxy?"
    DeleteThisProxy,
    /// "Delete this routing key? Clients using it will immediately lose access."
    DeleteThisRoutingKeyClientsUsingItWillImmediatelyLoseAccess,
    /// "Output types hint"
    DescribesModelOutputsItDoesNotDetermineTheAPIOperationOrRoute,
    /// "Detect chat protocols"
    DetectChatProtocols,
    /// "Detect decision endpoints"
    DetectDecisionEndpoints,
    /// "Detected at"
    DetectedAt,
    /// "Detected endpoint"
    DetectedEndpoint,
    /// "Detecting"
    Detecting,
    /// "Detection result"
    DetectionResult,
    /// "Detection results"
    DetectionResults,
    /// "Detection result URL mode does not match the endpoint."
    DetectionResultURLModeDoesNotMatchTheEndpoint,
    /// "Detection time"
    DetectionTime,
    /// "Dev build: data comes from the repository .dev/ directory"
    DevBuildDataComesFromTheRepositoryDevDirectory,
    /// "Development"
    Development,
    /// "诊断"
    Diagnostics,
    /// "对话"
    Dialogue,
    /// "Direct connection"
    DirectConnection,
    /// "Disable"
    Disable,
    /// "Disabled"
    Disabled,
    /// "Disable routing key"
    DisableRoutingKey,
    /// "Discard changes"
    DiscardChanges,
    /// "Display currency"
    DisplayCurrency,
    /// "Done"
    Done,
    /// "Do not use proxy"
    DoNotUseProxy,
    /// "Download"
    Download,
    /// "extra.json#DuplicateHeaderName"
    DuplicateHeaderName,
    /// "Duration"
    Duration,
    /// "Edit API key"
    EditAPIKey,
    /// "Edit endpoint address"
    EditEndpointAddress,
    /// "Edit model"
    EditModel,
    /// "Edit proxy"
    EditProxy,
    /// "Edit Routing Key"
    EditRoutingKey,
    /// "Edit routing key"
    EditRoutingKeyAria,
    /// "e.g. smart-router"
    EGSmartRouter,
    /// "空"
    Empty,
    /// "Enable"
    Enable,
    /// "Enabled"
    Enabled,
    /// "Enable routing key"
    EnableRoutingKey,
    /// "Enable to let external devices reach the gateway with these addresses."
    EnableExternalGatewayToShowItsEndpoints,
    /// "Endpoint actions"
    EndpointActions,
    /// "Endpoint address"
    EndpointAddress,
    /// "Endpoint applied and saved."
    EndpointAppliedAndSaved,
    /// "Endpoint model scope conflicts with bindings"
    EndpointModelScopeConflictsWithBindings,
    /// "Endpoint model scope hint"
    EndpointModelScopeHint,
    /// "Endpoint models must be a subset of provider models."
    EndpointModelsMustBeASubsetOfProviderModels,
    /// "Endpoints"
    Endpoints,
    /// "结束原因"
    EndReason,
    /// "Enter a name."
    EnterAName,
    /// "Enter a name for this routing key"
    EnterANameForThisRoutingKey,
    /// "Enter a valid URL."
    EnterAValidURL,
    /// "Enter a valid URL"
    EnterAValidAddress,
    /// "extra.json#EnterPositiveNumber"
    EnterPositiveNumber,
    /// "extra.json#EnterPositiveWholeNumber"
    EnterPositiveWholeNumber,
    /// "extra.json#EnterRetryCountRange"
    EnterRetryCountRange,
    /// "extra.json#EnterWholeNumberZeroOrMore"
    EnterWholeNumberZeroOrMore,
    /// "Environment variable"
    EnvironmentVariable,
    /// "错误信息"
    Error,
    /// "条事件"
    Events,
    /// "未捕获执行尝试或流事件详情。"
    ExecutionAttemptOrStreamEventDetailsWereNotCaptured,
    /// "执行轨迹"
    ExecutionTrace,
    /// "Exit app"
    ExitApp,
    /// "Expand"
    Expand,
    /// "展开全部"
    ExpandAll,
    /// "Expiration"
    Expiration,
    /// "extra.json#ExpirationInvalid"
    ExpirationInvalid,
    /// "Expiration is required."
    ExpirationIsRequired,
    /// "Expired"
    Expired,
    /// "Expires"
    Expires,
    /// "Expires at"
    ExpiresAt,
    /// "Exponential backoff"
    ExponentialBackoff,
    /// "Export"
    Export,
    /// "Export current configuration and SQLite data into a single JSON backup file. The export contains API keys and should be stored securely."
    ExportCurrentConfigurationAndSQLiteDataIntoASingleJSONBackupFile,
    /// "Export data"
    ExportData,
    /// "Export failed"
    ExportFailed,
    /// "Exported"
    Exported,
    /// "Exporting"
    Exporting,
    /// "F"
    F,
    /// "失败" / "Failed"
    Failed,
    /// "Failed requests"
    FailedRequests,
    /// "extra.json#FailedToClearCooldown"
    FailedToClearCooldown,
    /// "Failed to fetch models."
    FailedToFetchModels,
    /// "Failure fallback"
    FailureFallback,
    /// "Fallback models (one per line)"
    FallbackModelsOnePerLine,
    /// "Fallback targets"
    FallbackTargets,
    /// "Fastest"
    Fastest,
    /// "Fetching models…"
    FetchingModels,
    /// "Fetch models"
    FetchModels,
    /// "File dialog unavailable"
    FileDialogUnavailable,
    /// "Fill in provider name"
    FillInProviderName,
    /// "Fill in the default endpoint address before detecting protocols."
    FillInTheDefaultEndpointAddressBeforeDetectingProtocols,
    /// "Filter"
    Filter,
    /// "Filter call log credential"
    FilterCallLogCredential,
    /// "Filter call log model"
    FilterCallLogModel,
    /// "Filter call log source"
    FilterCallLogSource,
    /// "Filter call log status"
    FilterCallLogStatus,
    /// "Filter call log request mode"
    FilterCallLogStream,
    /// "筛选 JSON..."
    FilterJSON,
    /// "最终尝试"
    FinalAttempt,
    /// "Fingerprint"
    Fingerprint,
    /// "Fingerprint presets"
    FingerprintPresets,
    /// "First byte"
    FirstByte,
    /// "首字时间"
    FirstByteTime,
    /// "extra.json#FirstPage"
    FirstPage,
    /// "首字/总耗时"
    FirstTokenTotal,
    /// "Fixed key"
    FixedKey,
    /// "Follow global default"
    FollowGlobalDefault,
    /// "Follow the global default, or choose a dedicated proxy for this provider."
    FollowTheGlobalDefaultOrChooseADedicatedProxyForThisProvider,
    /// "extra.json#FontAttribution"
    FontAttribution,
    /// "Full mode"
    Full,
    /// "答案完成到协议终态帧之间的拖尾；不计入请求耗时。"
    GapBetweenAnswerCompletionAndTheProtocolTerminalFrameNotPartOfRe,
    /// "Gateway"
    Gateway,
    /// "Gateway address"
    GatewayAddress,
    /// "Gateway endpoint"
    GatewayEndpoint,
    /// "Gateway error"
    GatewayError,
    /// "Gateway starting"
    GatewayStarting,
    /// "Gateway status"
    GatewayStatus,
    /// "Gemini"
    Gemini,
    /// "Gemini full mode falls back to Base"
    GeminiFullModeFallsBackToBase,
    /// "Gemini endpoints only support Base URL mode."
    GeminiGenerateContentEndpointsOnlySupportBaseURLMode,
    /// "Gemini Interactions"
    GeminiInteractions,
    /// "Gemini Interactions Full URL cannot include a fragment."
    GeminiInteractionsFullURLCannotIncludeAFragment,
    /// "Gemini Interactions Full URL must end with /interactions."
    GeminiInteractionsFullURLMustEndWithInteractions,
    /// "Get gateway address"
    GetGatewayAddress,
    /// "Get models"
    GetModels,
    /// "Get routing key"
    GetRoutingKey,
    /// "Get started"
    GetStarted,
    /// "Global fallback"
    GlobalFallback,
    /// "Go to Download"
    GoToDownload,
    /// "Group name"
    GroupName,
    /// "Header name"
    HeaderName,
    /// "Headers"
    Headers,
    /// "Header value"
    HeaderValue,
    /// "Healthy"
    Healthy,
    /// "Hide"
    Hide,
    /// "收起参数"
    HideArgs,
    /// "Hide routing key"
    HideRoutingKey,
    /// "high"
    High,
    /// "Host"
    Host,
    /// "extra.json#HostInvalidHint"
    HostInvalidHint,
    /// "Image"
    Image,
    /// "Included in a decision endpoint model scope"
    IncludedInADecisionEndpointModelScope,
    /// "不完整"
    Incomplete,
    /// "不完整原因"
    IncompleteReason,
    /// "Input" / "输入"
    Input,
    /// "Input price"
    InputPrice,
    /// "= input price"
    InputPricePlaceholder,
    /// "Input tokens"
    InputTokens,
    /// "Input types"
    InputTypes,
    /// "IP blacklist"
    IpBlacklist,
    /// "IP blacklist hint"
    IpBlacklistHint,
    /// "Invalid IP or CIDR"
    IpBlacklistInvalid,
    /// "extra.json#InsteadOfRequested"
    InsteadOfRequested,
    /// "JSON 原文"
    JSONRaw,
    /// "跳转工具调用"
    JumpToToolCall,
    /// "跳转工具结果"
    JumpToToolResult,
    /// "USD per 1M"
    K1M,
    /// "30d"
    K30d,
    /// "30 days"
    K30Days,
    /// "7d"
    K7d,
    /// "7 days"
    K7Days,
    /// "90 days"
    K90Days,
    /// "Keep one provider across turns of the same session so its prompt cache stays warm. The binding is released when the target turns unhealthy."
    KeepOneProviderAcrossTurnsOfTheSameSessionSoItsPromptCacheStaysW,
    /// "Keep sessions and prefixes on the same upstream to improve prompt cache hits. All actions default to off."
    KeepSessionsAndPrefixesOnTheSameUpstreamToImprovePromptCacheHits,
    /// "Keep the last successful target for the same session; re-pick when it goes unhealthy."
    KeepTheLastSuccessfulTargetForTheSameSessionRePickWhenItGoesUnhe,
    /// "Key label" / "密钥"
    Key,
    /// "Key name"
    KeyName,
    /// "Key name already exists."
    KeyNameAlreadyExists,
    /// "Key status"
    KeyStatus,
    /// "Key strategy"
    KeyStrategy,
    /// "External access uses plain HTTP. Enable it only on trusted networks."
    ExternalAccessUsesPlainHTTPEnableItOnlyOnTrustedNetworks,
    /// "External gateway addresses"
    ExternalAddresses,
    /// "External gateway address"
    ExternalGatewayAddress,
    /// "External gateway address hint"
    ExternalGatewayAddressHint,
    /// "External only"
    ExternalOnly,
    /// "Last 30 days"
    Last30Days,
    /// "Last checked"
    LastChecked,
    /// "Last month"
    LastMonth,
    /// "extra.json#LastPage"
    LastPage,
    /// "Last used"
    LastUsed,
    /// "Latency"
    Latency,
    /// "Leave both empty for unlimited quota. Cost and all-time token quotas are enforced on actual usage; windowed token quotas are estimated before forwarding and reset on restart."
    LeaveBothEmptyForUnlimitedQuotaCostAndAllTimeTokenQuotasAreEnfor,
    /// "Leave empty to allow all models"
    LeaveEmptyToAllowAllModels,
    /// "Legacy Gemini provider type is read-only"
    LegacyGeminiProviderTypeIsReadOnly,
    /// "Less"
    Less,
    /// "Limit"
    Limit,
    /// "Listen address"
    ListenAddress,
    /// "Listen address applied"
    ListenAddressApplied,
    /// "Load balancing"
    LoadBalancing,
    /// "Load balancing weight"
    LoadBalancingWeight,
    /// "正在加载调用日志"
    LoadingCallLogs,
    /// "正在加载详情..."
    LoadingDetails,
    /// "加载更多"
    LoadMore,
    /// "Local gateway address"
    LocalGatewayAddress,
    /// "Local gateway address hint"
    LocalGatewayAddressHint,
    /// "Local only"
    LocalOnly,
    /// "extra.json#LogDirectory"
    LogDirectory,
    /// "Long-context tiers"
    LongContextTiers,
    /// "low"
    Low,
    /// "M"
    M,
    /// "Manage address"
    ManageAddress,
    /// "Manage keys"
    ManageKeys,
    /// "Management address"
    ManagementAddress,
    /// "Manage models"
    ManageModels,
    /// "Manage & speed test"
    ManageSpeedTest,
    /// "extra.json#Maximize"
    Maximize,
    /// "Max output tokens"
    MaxOutputTokens,
    /// "内容 10% 到 90% 的实测跨度；接近 0 说明上游把内容一次性倒了出来。"
    MeasuredSpanOfTheContentS10To90NearZeroMeansTheVendorDumpedItInO,
    /// "思考内容的 10% 到 90% 跨度；仅诊断，不计入吞吐。"
    MeasuredSpanOfThinkingContent1090DiagnosticsOnlyNotPartOfThrough,
    /// "medium"
    Medium,
    /// "消息"
    Messages,
    /// "minimal"
    Minimal,
    /// "extra.json#Minimize"
    Minimize,
    /// "Model" / "模型"
    Model,
    /// "Model capabilities"
    ModelCapabilities,
    /// "extra.json#ModelCountPlural"
    ModelCountPlural,
    /// "extra.json#ModelCountSingular"
    ModelCountSingular,
    /// "Model endpoints"
    ModelEndpoints,
    /// "Model group"
    ModelGroup,
    /// "Model group deleted"
    ModelGroupDeleted,
    /// "Model group name already exists."
    ModelGroupNameAlreadyExists,
    /// "Model groups"
    ModelGroups,
    /// "Model has been removed from the provider."
    ModelHasBeenRemovedFromTheProvider,
    /// "Model name"
    ModelName,
    /// "Model name already exists."
    ModelNameAlreadyExists,
    /// "未配置模型价格"
    ModelPriceNotConfigured,
    /// "Model restrictions"
    ModelRestrictions,
    /// "Models"
    Models,
    /// "Model scope"
    ModelScope,
    /// "Models list"
    ModelsList,
    /// "More"
    More,
    /// "Name"
    Name,
    /// "Name cannot contain a slash."
    NameCannotContainASlash,
    /// "Named proxies referenced by the global default or individual providers."
    NamedProxiesReferencedByTheGlobalDefaultOrIndividualProviders,
    /// "Name is required."
    NameIsRequired,
    /// navigation.api-keys
    NavApiKeys,
    /// navigation.call-log-detail
    NavCallLogDetail,
    /// navigation.call-logs
    NavCallLogs,
    /// navigation.manage
    NavManage,
    /// navigation.providers
    NavProviders,
    /// navigation.quickstart
    NavQuickstart,
    /// navigation.settings
    NavSettings,
    /// navigation.usage-stats
    NavUsageStats,
    /// "Network proxy"
    NetworkProxy,
    /// "Never"
    Never,
    /// "New model group"
    NewModelGroup,
    /// "New provider"
    NewProvider,
    /// "New version available"
    NewVersionAvailable,
    /// "Next month"
    NextMonth,
    /// "Next page" / "下一页"
    NextPage,
    /// "Next retry wait"
    NextRetryWait,
    /// "No"
    No,
    /// "No API keys yet. Click Add API key to add one."
    NoAPIKeysYetClickAddKeyToAddOne,
    /// "No available models"
    NoAvailableModels,
    /// "未捕获正文（正文捕获已关闭或该记录无正文，可在 设置 → 可观测性 中开启）"
    NoBodyCapturedBodyCaptureIsOffOrThisRecordHasNoBodyEnableItInSet,
    /// "暂无调用日志"
    NoCallLogs,
    /// "No custom headers yet."
    NoCustomHeadersYet,
    /// "No custom proxies yet."
    NoCustomProxiesYet,
    /// "No data available for this metric."
    NoDataAvailableForThisMetric,
    /// "No endpoints yet"
    NoEndpointsYet,
    /// "No failed requests in the selected range."
    NoFailedRequestsInTheSelectedRange,
    /// "No fingerprint preset selected"
    NoFingerprintPresetSelected,
    /// "No external address detected. Check the host network connection."
    NoExternalAddressDetectedCheckTheHostNetworkConnection,
    /// "No longer exists"
    NoLongerExists,
    /// "无匹配行"
    NoMatchingLines,
    /// "无匹配消息"
    NoMatchingMessages,
    /// "No matching model groups"
    NoMatchingModelGroups,
    /// "No matching models"
    NoMatchingModels,
    /// "No matching providers and models"
    NoMatchingProvidersAndModels,
    /// "No matching routing keys"
    NoMatchingRoutingKeys,
    /// "No model groups configured"
    NoModelGroupsConfigured,
    /// "No models available"
    NoModelsAvailable,
    /// "No models configured"
    NoModelsConfigured,
    /// "none"
    None,
    /// "Non-streaming"
    NonStreaming,
    /// "No priced usage data available."
    NoPricedUsageDataAvailable,
    /// "No probe model available for decision endpoint."
    NoProbeModelAvailableForDecisionEndpoint,
    /// "No providers configured"
    NoProvidersConfigured,
    /// "No provider serves this model."
    NoProviderServesThisModel,
    /// "No proxy preset selected"
    NoProxyPresetSelected,
    /// "无请求正文"
    NoRequestBody,
    /// "无请求头"
    NoRequestHeaders,
    /// "No response"
    NoResponse,
    /// "无响应正文"
    NoResponseBody,
    /// "无响应头"
    NoResponseHeaders,
    /// "No retry attempts"
    NoRetryAttempts,
    /// "No routing keys configured"
    NoRoutingKeysConfigured,
    /// "No target models yet"
    NoTargetModelsYet,
    /// "未捕获"
    NotCaptured,
    /// "Not checked"
    NotChecked,
    /// "Not configured"
    NotConfigured,
    /// "请求未声明工具"
    NoToolsDeclaredInTheRequest,
    /// "未路由"
    NotRouted,
    /// "not running"
    NotRunning,
    /// "Not set"
    NotSet,
    /// "No unavailable models"
    NoUnavailableModels,
    /// "无上游尝试明细"
    NoUpstreamAttemptDetails,
    /// "No usage data available."
    NoUsageDataAvailable,
    /// "Now the last day"
    NowTheLastDay,
    /// "Observability"
    Observability,
    /// "Off"
    Off,
    /// "Once requests are flowing, watch them land in Call Logs and Usage stats."
    OnceRequestsAreFlowingWatchThemLandInCallLogsAndUsageStats,
    /// "Only http and https URLs are supported."
    OnlyHttpAndHttpsURLsAreSupported,
    /// "Only http, https, socks5 and socks5h are supported."
    OnlyHttpHttpsSocks5AndSocks5hAreSupported,
    /// "On other computers, set the base URL to the external gateway address above and send a routing key."
    OnOtherComputersSetTheBaseURLToTheExternalGatewayAddressAboveAndSendARouting,
    /// "OpenAI Chat"
    OpenAIChat,
    /// "OpenAI compatible"
    OpenAICompatible,
    /// "OpenAI Decisions"
    OpenAIDecisions,
    /// "Open call logs"
    OpenCallLogs,
    /// "Open fullscreen JSON viewer"
    OpenFullscreenJSONViewer,
    /// "Optional"
    Optional,
    /// "原始请求"
    Original,
    /// "Output" / "输出"
    Output,
    /// "Output price"
    OutputPrice,
    /// "输出速度"
    OutputSpeed,
    /// "Output tokens"
    OutputTokens,
    /// "Output types"
    OutputTypes,
    /// "Override individual headers supplied by the client fingerprint preset."
    OverrideIndividualHeadersSuppliedByTheClientFingerprintPreset,
    /// "Overview"
    Overview,
    /// "extra.json#PageNumber"
    PageNumber,
    /// "正在解析正文..."
    ParsingBody,
    /// "Pass through"
    PassThrough,
    /// "Pass through client identity"
    PassThroughClientIdentity,
    /// "Password"
    Password,
    /// "Paused"
    Paused,
    /// "Pause service"
    PauseService,
    /// "Pause the gateway without stopping the management panel; clients cannot reach the gateway while it is paused."
    PauseTheGatewayWithoutStoppingTheManagementPanelClientsCannotRea,
    /// "Pending"
    Pending,
    /// "per day"
    PerDay,
    /// "per hour"
    PerHour,
    /// "per minute"
    PerMinute,
    /// "per month"
    PerMonth,
    /// "每页"
    PerPage,
    /// "per week"
    PerWeek,
    /// "extra.json#PerWindowPrefix"
    PerWindowPrefix,
    /// "Pick a model name and check the providers to add; one target will be added per checked provider."
    PickAModelNameAndCheckTheProvidersToAddOneTargetWillBeAddedPerCh,
    /// "Pick a target at random by weight across all enabled targets."
    PickATargetAtRandomByWeightAcrossAllEnabledTargets,
    /// "Pick the first day, then the last"
    PickTheFirstDayThenTheLast,
    /// "Pin requests that share the same cache_control prefix to the provider that served them first."
    PinRequestsThatShareTheSameCacheControlPrefixToTheProviderThatSe,
    /// "Port"
    Port,
    /// "Port must be between 1 and 65535."
    PortMustBeBetween1And65535,
    /// "Prefix pinning"
    PrefixPinning,
    /// "Preset name already exists."
    PresetNameAlreadyExists,
    /// "Preset name is required."
    PresetNameIsRequired,
    /// "Presets count from creation. The key stops working at the expiry time."
    PresetsCountFromCreationTheKeyStopsWorkingAtTheExpiryTime,
    /// "Previous month"
    PreviousMonth,
    /// "Previous page" / "上一页"
    PreviousPage,
    /// "The previously selected external address is unavailable; using the recommended address instead: "
    PreviouslySelectedExternalAddressIsUnavailableUsingRecommendedInstead,
    /// "Priced"
    Priced,
    /// "Pricing"
    Pricing,
    /// "Primary/backup"
    PrimaryBackup,
    /// "Priority follows list order: the higher up, the earlier it is tried."
    PriorityFollowsListOrderTheHigherUpTheEarlierItIsTried,
    /// "Processing"
    Processing,
    /// "Promoting endpoint drops model scope"
    PromotingEndpointDropsModelScope,
    /// "Protocol binding"
    ProtocolBinding,
    /// "未识别协议,按原文解析"
    ProtocolNotRecognizedParsedAsRawText,
    /// "Provider" / "供应商"
    Provider,
    /// "Provider has been removed."
    ProviderHasBeenRemoved,
    /// "Provider name"
    ProviderName,
    /// "Provider name already exists."
    ProviderNameAlreadyExists,
    /// "Providers"
    Providers,
    /// "Providers can override this per provider."
    ProvidersCanOverrideThisPerProvider,
    /// "Provider status"
    ProviderStatus,
    /// "Providers using this proxy will fall back to the global default."
    ProvidersUsingThisProxyWillFallBackToTheGlobalDefault,
    /// "Proxies to check"
    ProxiesToCheck,
    /// "Proxy"
    Proxy,
    /// "Proxy address"
    ProxyAddress,
    /// "代理出口"
    ProxyEgress,
    /// "Proxy is reachable."
    ProxyIsReachable,
    /// "Proxy name"
    ProxyName,
    /// "Proxy server"
    ProxyServer,
    /// "Proxy server is required."
    ProxyServerIsRequired,
    /// "Proxy source"
    ProxySource,
    /// "Proxy test failed."
    ProxyTestFailed,
    /// "排队等待"
    QueueWait,
    /// "Quick add"
    QuickAdd,
    /// "Quick add target models"
    QuickAddTargetModels,
    /// "Quickstart"
    Quickstart,
    /// "Quota exhausted"
    QuotaExhausted,
    /// "Quota settings"
    QuotaSettings,
    /// "Range"
    Range,
    /// "Rankings"
    Rankings,
    /// "Read-only"
    ReadOnly,
    /// "Realtime updates connected"
    RealtimeUpdatesConnected,
    /// "Reasoning capability"
    Reasoning,
    /// "思考"
    ReasoningThinking,
    /// "Reasoning effort"
    ReasoningEffort,
    /// "Re-check"
    ReCheck,
    /// "Recommended"
    RecommendedExternalAddress,
    /// "Reconnecting to realtime updates"
    ReconnectingToRealtimeUpdates,
    /// "Refresh call logs"
    RefreshCallLogs,
    /// "Refresh key status"
    RefreshKeyStatus,
    /// "Refresh usage"
    RefreshUsage,
    /// "Refresh usage stats"
    RefreshUsageStats,
    /// "Remove"
    Remove,
    /// "Removed"
    Removed,
    /// "Remove key"
    RemoveKey,
    /// "Remove model"
    RemoveModel,
    /// "Remove provider"
    RemoveProvider,
    /// "Remove routing key"
    RemoveRoutingKey,
    /// "Remove target"
    RemoveTarget,
    /// "Remove tier"
    RemoveTier,
    /// "cURL 重放"
    ReplayAsCURL,
    /// "请求"
    Request,
    /// "请求与路由"
    RequestAndRouting,
    /// "请求尝试"
    RequestAttempts,
    /// "请求正文"
    RequestBody,
    /// "请求详情区域"
    RequestDetailSections,
    /// "请求耗时"
    RequestDuration,
    /// "请求模型"
    RequestedModel,
    /// "请求端点"
    RequestEndpoint,
    /// "请求头"
    RequestHeaders,
    /// "请求 ID"
    RequestID,
    /// "请求进行中,完成后可查看正文与响应头。"
    RequestInProgressBodyAndHeadersBecomeAvailableAfterCompletion,
    /// "请求概览"
    RequestOverview,
    /// "未找到请求记录"
    RequestRecordNotFound,
    /// "请求与响应"
    RequestResponse,
    /// "请求/响应详情"
    RequestResponseDetails,
    /// "请求来源"
    RequestSource,
    /// "来源限制提示"
    RequestSourceHint,
    /// "Requests"
    Requests,
    /// "Request URL"
    RequestURL,
    /// "响应"
    Response,
    /// "响应正文"
    ResponseBody,
    /// "响应内容较长，内容预览仅显示前 32,000 个字符；完整内容请切换到「JSON 原文」或下载。"
    ResponsePreviewTruncated,
    /// "响应头"
    ResponseHeaders,
    /// "Responses"
    Responses,
    /// "Restart command"
    RestartCommand,
    /// "extra.json#Restore"
    Restore,
    /// "Result"
    Result,
    /// "Resume service"
    ResumeService,
    /// "Resume the gateway before changing its address"
    ResumeTheGatewayBeforeChangingItsAddress,
    /// "Retry"
    Retry,
    /// "重试请求"
    RetryRequest,
    /// "Retry count"
    RetryCount,
    /// "重试累计"
    RetryTotal,
    /// "extra.json#RoleFilter"
    RoleFilter,
    /// "角色分布"
    Roles,
    /// "Base mode hint"
    RootURLEndpointPathIsAppendedClickToSwitchToFull,
    /// "Routing key"
    RoutingKey,
    /// "Routing key created"
    RoutingKeyCreated,
    /// "Routing keys"
    RoutingKeys,
    /// "Routing strategy"
    RoutingStrategy,
    /// "Running"
    Running,
    /// "正在执行"
    RunningInProgress,
    /// "running"
    RunningLabel,
    /// "Sa"
    S,
    /// "Su"
    WeekdaySunday,
    /// "已脱敏,认证头已过滤"
    SanitizedAuthHeadersRemoved,
    /// "Save"
    Save,
    /// "Saved configuration"
    SavedConfiguration,
    /// "Save endpoint"
    SaveEndpoint,
    /// "extra.json#SavePreferencesFailed"
    SavePreferencesFailed,
    /// "搜索请求 ID、模型、密钥"
    SearchByRequestIDModelOrKey,
    /// "Search call logs"
    SearchCallLogs,
    /// "搜索消息"
    SearchMessages,
    /// "Search model groups"
    SearchModelGroups,
    /// "Search models"
    SearchModels,
    /// "Search providers and models"
    SearchProvidersAndModels,
    /// "Search routing keys"
    SearchRoutingKeys,
    /// "Secret"
    Secret,
    /// "Select all"
    SelectAll,
    /// "Select a model group to view details"
    SelectAModelGroupToViewDetails,
    /// "Select a provider to view details"
    SelectAProviderToViewDetails,
    /// "Select at least one model for a decision endpoint."
    SelectAtLeastOneModelForADecisionEndpoint,
    /// "Select at least one output type"
    SelectAtLeastOneOutputType,
    /// "Select model"
    SelectModel,
    /// "出站偏移"
    SentOffset,
    /// "Server"
    Server,
    /// "Service control"
    ServiceControl,
    /// "Service control is unavailable"
    ServiceControlIsUnavailable,
    /// "Service failed to start"
    ServiceFailedToStart,
    /// "Service stopped"
    ServiceStopped,
    /// "Session stickiness"
    SessionStickiness,
    /// "Session sticky"
    SessionSticky,
    /// "Set as default"
    SetAsDefault,
    /// "Set key"
    SetKey,
    /// "去定价"
    SetPricing,
    /// "外部"
    SourceExternal,
    /// "外部来源提示"
    SourceExternalTooltip,
    /// "本地"
    SourceLocal,
    /// "本地来源提示"
    SourceLocalTooltip,
    /// settings.about
    SettingsAbout,
    /// settings.aboutDescription
    SettingsAboutDescription,
    /// settings.bodyRetention
    SettingsBodyRetention,
    /// settings.bodyRetentionDescription
    SettingsBodyRetentionDescription,
    /// settings.callLogs
    SettingsCallLogs,
    /// settings.callLogsDescription
    SettingsCallLogsDescription,
    /// settings.captureBodies
    SettingsCaptureBodies,
    /// settings.captureBodiesDescription
    SettingsCaptureBodiesDescription,
    /// settings.data
    SettingsData,
    /// settings.dataManagement
    SettingsDataManagement,
    /// settings.gateway
    SettingsGateway,
    /// settings.general
    SettingsGeneral,
    /// settings.group.app
    SettingsGroupApp,
    /// settings.group.connection
    SettingsGroupConnection,
    /// settings.group.requestHandling
    SettingsGroupRequestHandling,
    /// settings.language
    SettingsLanguage,
    /// settings.languageChinese
    SettingsLanguageChinese,
    /// settings.languageEnglish
    SettingsLanguageEnglish,
    /// settings.languageSystem
    SettingsLanguageSystem,
    /// settings.launchAtLogin
    SettingsLaunchAtLogin,
    /// settings.launchAtLoginDescription
    SettingsLaunchAtLoginDescription,
    /// settings.logs-data
    SettingsLogsData,
    /// settings.network
    SettingsNetwork,
    /// settings.numberUnits
    SettingsNumberUnits,
    /// settings.numberUnitsEn
    SettingsNumberUnitsEn,
    /// settings.numberUnitsSystem
    SettingsNumberUnitsSystem,
    /// settings.numberUnitsZh
    SettingsNumberUnitsZh,
    /// settings.proxy
    SettingsProxy,
    /// settings.routingFallback
    SettingsRoutingFallback,
    /// settings.theme
    SettingsTheme,
    /// settings.themeDark
    SettingsThemeDark,
    /// settings.themeLight
    SettingsThemeLight,
    /// settings.themeSystem
    SettingsThemeSystem,
    /// "Show"
    Show,
    /// "Show full content"
    ShowFullContent,
    /// "显示"
    Showing,
    /// "仅显示前 2000 行"
    ShowingFirst2000LinesOnly,
    /// "仅显示最近 {n} 条记录"
    ShowingTheMostRecentNRecords,
    /// "Show routing key"
    ShowRoutingKey,
    /// "Smart configuration"
    SmartConfig,
    /// "Match built-in model info by model name"
    SmartConfigHint,
    /// "Smart configuration matched for this model"
    SmartConfigMatched,
    /// "Speed test"
    SpeedTest,
    /// "Speed test sends a lightweight request and does not consume balance."
    SpeedTestSendsALightweightRequestAndDoesNotConsumeBalance,
    /// "Start check"
    StartCheck,
    /// "发起时间"
    StartedAt,
    /// "Statistics window"
    StatisticsWindow,
    /// "Status" / "状态"
    Status,
    /// "Sticky TTL (seconds)"
    StickyTTLSeconds,
    /// "stopped"
    Stopped,
    /// "Stopping service"
    StoppingService,
    /// "Stop service"
    StopService,
    /// "Stop the service now? The gateway stops and clients are disconnected."
    StopTheServiceNowTheGatewayStopsAndClientsAreDisconnected,
    /// "流事件"
    StreamEvents,
    /// "Streaming"
    Streaming,
    /// "Streaming output"
    StreamingOutput,
    /// "流式请求"
    StreamingRequest,
    /// "Structured output"
    StructuredOutput,
    /// "Successful requests"
    SuccessfulRequests,
    /// "Success rate"
    SuccessRate,
    /// "Supports"
    Supports,
    /// "Gateway address switching"
    SwitchingAddress,
    /// "Applying gateway address"
    SwitchingGatewayAddress,
    /// "系统"
    System,
    /// "System One"
    SystemOne,
    /// "Tu"
    T,
    /// "Th"
    WeekdayThursday,
    /// "收尾排空"
    TailDrain,
    /// "Target model pool"
    TargetModelPool,
    /// "Targets"
    Targets,
    /// "Targets to check"
    TargetsToCheck,
    /// "终态未知"
    TerminalStateUnknown,
    /// "Testing proxy"
    TestingProxy,
    /// "Testing speed"
    TestingSpeed,
    /// "Test proxy"
    TestProxy,
    /// "Text"
    Text,
    /// "Endpoint help"
    TheDefaultEndpointIsTheFallbackOtherEndpointsMatchTheClientProto,
    /// "Gateway address is fixed by environment variables"
    TheGatewayAddressIsFixedByEnvironmentVariablesChangeTheStartupCo,
    /// "Gateway will listen on a non-loopback address"
    TheGatewayWillListenOnANonLoopbackAddressExternalDevicesMayConnectMak,
    /// "The stop request was accepted; waiting for the process to exit."
    TheStopRequestWasAcceptedWaitingForTheProcessToExit,
    /// "Thinking"
    Thinking,
    /// "思考耗时"
    ThinkingTime,
    /// "This action is applied immediately to the draft config and will auto-save with other changes."
    ThisActionIsAppliedImmediatelyToTheDraftConfigAndWillAutoSaveWit,
    /// "This address already exists."
    ThisAddressAlreadyExists,
    /// "This endpoint is already the default."
    ThisEndpointIsAlreadyTheDefault,
    /// "This month"
    ThisMonth,
    /// "This provider name is reserved."
    ThisProviderNameIsReserved,
    /// "This proxy points at WRouter's own gateway port and would loop requests back."
    ThisProxyPointsAtWRouterSOwnGatewayPortAndWouldLoopRequestsBack,
    /// "时间"
    Time,
    /// "从请求开始到上游请求发出的时间；首字延迟减去它就是供应商侧的耗时。"
    TimeFromRequestStartToTheUpstreamRequestGoingOutFirstTokenLatenc,
    /// "首个答案 token 的时刻；不含思考。"
    TimeToTheFirstAnswerTokenExcludesThinking,
    /// "耗时与速度"
    TimingAndThroughput,
    /// "Today"
    Today,
    /// "Token"
    Token,
    /// "Token quota"
    TokenQuota,
    /// "Tokens"
    Tokens,
    /// "Tokens consumed"
    TokensConsumed,
    /// "Token 用量"
    TokenUsage,
    /// "工具参数"
    ToolArgs,
    /// "工具调用"
    ToolCall,
    /// "Tool calling"
    ToolCalling,
    /// "工具声明"
    ToolDeclarations,
    /// "工具结果"
    ToolResult,
    /// "Top models"
    TopModels,
    /// "Total" / "总计"
    Total,
    /// "Total cost"
    TotalCost,
    /// "Total tokens"
    TotalTokens,
    /// "Total weight"
    TotalWeight,
    /// "truncated"
    Truncated,
    /// "Try targets in list order (top first); fall to the next on failure."
    TryTargetsInListOrderTopFirstFallToTheNextOnFailure,
    /// "类型"
    Type,
    /// "Units"
    UnitsCompactEn,
    /// "单位"
    UnitsCompactZh,
    /// "Unavailable"
    Unavailable,
    /// "Unavailable models"
    UnavailableModels,
    /// "Unlimited"
    Unlimited,
    /// "Unnamed"
    Unnamed,
    /// "Unnamed provider"
    UnnamedProvider,
    /// "Unpriced"
    Unpriced,
    /// "Unused"
    Unused,
    /// "Update check failed"
    UpdateCheckFailed,
    /// "extra.json#UpstreamEchoedModel"
    UpstreamEchoedModel,
    /// "上游请求"
    UpstreamRequest,
    /// "未捕获上游请求"
    UpstreamRequestNotCaptured,
    /// "已捕获上游请求/响应"
    UpstreamRequestResponseCaptured,
    /// "上游响应"
    UpstreamResponse,
    /// "未捕获上游响应"
    UpstreamResponseNotCaptured,
    /// "Upstream usage inconsistent"
    UpstreamUsageInconsistent,
    /// "Up to Date"
    UpToDate,
    /// "URL already added"
    URLAlreadyAdded,
    /// "用量"
    Usage,
    /// "Usage over time"
    UsageOverTime,
    /// "Usage trend"
    UsageTrend,
    /// "USD"
    USD,
    /// "USD to CNY rate"
    USDToCNYRate,
    /// "Use a custom proxy"
    UseACustomProxy,
    /// "Use custom proxy"
    UseCustomProxy,
    /// "Used"
    Used,
    /// "Username"
    Username,
    /// "Use this URL"
    UseThisURL,
    /// "Vector"
    Vector,
    /// "Verify connectivity:"
    VerifyConnectivity,
    /// "Video"
    Video,
    /// "查看参数 JSON"
    ViewArgsJSON,
    /// "查看详情"
    ViewDetails,
    /// "查看原始 JSON"
    ViewRawJSON,
    /// "查看请求/响应详情"
    ViewRequestResponseDetails,
    /// "Virtual adapter"
    VirtualAdapter,
    /// "Virtual adapters are usually reachable only from local VMs, WSL, or containers; other external devices may not reach them."
    VirtualAdaptersAreUsuallyReachableOnlyFromLocalVMsWSLOrContainers,
    /// "可见 Token ÷ 解码窗口实测时长；隐藏思考行剔除思考 Token 并用答案流时长。仅成功流式行；批量投递与短样本（<100ms 或 <1s 且长等待）作废。"
    VisibleTokensMeasuredDecodeWindowHiddenReasoningRowsSubtractReas,
    /// "W"
    W,
    /// "Honored upstream Retry-After"
    WaitHonoredFromUpstreamRetryAfterHeader,
    /// "Warning"
    Warning,
    /// "Weight"
    Weight,
    /// "extra.json#WeightMustBeAPositiveWholeNumber"
    WeightMustBeAPositiveWholeNumber,
    /// "What to do when the primary model attempt fails: retry it, walk a fallback model chain, or stop."
    WhatToDoWhenThePrimaryModelAttemptFailsRetryItWalkAFallbackModel,
    /// "External access hint"
    WhenEnabledTheGatewayListensOnAllInterfaces0000AndExternalDevices,
    /// "Without a routing key, the gateway rejects every client request (401)."
    WithoutARoutingKeyTheGatewayRejectsEveryClientRequest401,
    /// "xhigh"
    Xhigh,
    /// "Yes"
    Yes,
    /// "Yesterday"
    Yesterday,
    /// "You can view or copy this key anytime from the list."
    YouCanViewOrCopyThisKeyAnytimeFromTheList,
}

#[rustfmt::skip]
impl TextKey {
    /// 全部稳定 ID（生成器按 ID 排序）。
    pub const ALL: &'static [TextKey] = &[ TextKey::AboutWRouter, TextKey::AboveTokens, TextKey::Access, TextKey::Account, TextKey::Activity, TextKey::Add, TextKey::AddAPIKey, TextKey::AddAtLeastOneAPIKeyBeforeDetectingProtocols, TextKey::AddAtLeastOneModelBeforeDetectingProtocols, TextKey::Added, TextKey::AddEndpointToCompare, TextKey::AddHeader, TextKey::AddKey, TextKey::AddModel, TextKey::AddModelGroup, TextKey::AddModelProviders, TextKey::AddProvider, TextKey::AddProxy, TextKey::AddressesProbedWhenCheckingProxyAvailabilityCustomTargetsAreSave, TextKey::AddressSource, TextKey::AddRoutingKey, TextKey::AddTier, TextKey::AdvancedSettings, TextKey::AggregateModel, TextKey::All, TextKey::AllClients, TextKey::AllKeys, TextKey::AllModels, TextKey::AllRequestModes, TextKey::AllSources, TextKey::AllStatuses, TextKey::AllowInboundTCPInTheHostFirewallPrivateNetwork, TextKey::AllowExternalAccess, TextKey::AllowedIps, TextKey::AllowedIpsHint, TextKey::AllowedIpsInvalid, TextKey::AllReportedOutputTokensTotalRequestTimeIncludingFirstTokenThinki, TextKey::AllRoles, TextKey::AllRoutingKeys, TextKey::AllTime, TextKey::AnswerTTFT, TextKey::Anthropic, TextKey::AnthropicCompatible, TextKey::APIKey, TextKey::APIKeyActions, TextKey::AppearanceAndDisplay, TextKey::ApplyAddress, TextKey::ApplyAndSave, TextKey::AreaChart, TextKey::AtMost12CustomCheckTargets, TextKey::Attempt, TextKey::AttemptDuration, TextKey::AttemptID, TextKey::Audio, TextKey::Auto, TextKey::AutoMatchTheClientProtocolASelectedProtocolTakesPriorityAndUsesI, TextKey::AutoPreferTheDecisionEndpointMatchingTheClientShapeThenTryTheSib, TextKey::AutoRecommendedExternalAddress, TextKey::AutoSelectFastest, TextKey::Available, TextKey::AvailableModels, TextKey::BackendExited, TextKey::BackendExitTimedOut, TextKey::BackendNotResponding, TextKey::BackendUnreachableHint, TextKey::BackToApp, TextKey::BackToCallLogs, TextKey::BarChart, TextKey::Base, TextKey::BaseCompatibility, TextKey::BasicInfo, TextKey::BillableInput, TextKey::Body, TextKey::BuiltIn, TextKey::BuiltInPreset, TextKey::Cache, TextKey::CacheAffinity, TextKey::CachedReadTokensDividedByProtocolAwarePromptTokensInTheSelectedR, TextKey::CachedTokens, TextKey::CacheHitRate, TextKey::CacheHitRateColumn, TextKey::CacheRead, TextKey::CacheReadShort, TextKey::CacheReadPrice, TextKey::CacheWrite, TextKey::CacheWriteShort, TextKey::CacheWritePrice, TextKey::CallLogPageSize, TextKey::Calls, TextKey::Cancel, TextKey::Canceled, TextKey::CallerIp, TextKey::Characters, TextKey::Chat, TextKey::CheckAvailability, TextKey::CheckForUpdates, TextKey::CheckingForUpdates, TextKey::CheckPricingFields, TextKey::CheckResults, TextKey::CheckTargets, TextKey::ChooseTheExternalAddressShownOnQuickstartTheGatewayStillListensOnAllInterfaces, TextKey::Clamped, TextKey::Clear, TextKey::ClearAll, TextKey::ClearCooldown, TextKey::ClearFilters, TextKey::ClearSelection, TextKey::ClickAddToCreateOne, TextKey::Client, TextKey::ClientFingerprint, TextKey::ClientFingerprintHint, TextKey::ClientPerformanceRankingsAreNotAvailableYet, TextKey::Clients, TextKey::ClientsAreIdentifiedByTheUserAgentProductNameSoDifferentVersions, TextKey::ClientsCallingThisAggregateNameWillStopResolving, TextKey::ClientsCallThisAggregateAsWRouterNameItResolvesToTheTargetModels, TextKey::Close, TextKey::CloseDialog, TextKey::CloseFullscreenJSONViewer, TextKey::ClosingTheWindowStopsTheBackendServiceAsWell, TextKey::CNY, TextKey::CNY1M, TextKey::Collapse, TextKey::CollapseAll, TextKey::CombineModelsFromMultipleProvidersBehindOneCallableName, TextKey::Completed, TextKey::CompleteURLCalledAsIsClickToSwitchToBase, TextKey::ConfigDirectory, TextKey::ConfigLoadFailed, TextKey::ConfigNotLoadedHint, TextKey::ConfigureProxiesInSettings, TextKey::Confirm, TextKey::ConfirmAllModels, TextKey::ConfirmDecisionEndpointAllModels, TextKey::ContentPreview, TextKey::Contents, TextKey::ContentSpan, TextKey::ContextWindow, TextKey::ControlWhichClientIdentityIsSentToTheUpstreamProvider, TextKey::Conversation, TextKey::ConversionChain, TextKey::ConversionDiagnostics, TextKey::CooldownCleared, TextKey::CoolingDown, TextKey::Copied, TextKey::CopiedRoutingKey, TextKey::Copy, TextKey::CopyAProviderModelNameBelowIntoTheClientModelField, TextKey::CopyArgs, TextKey::CopyARoutingKeyBelowAndUseItAsTheClientAPIKey, TextKey::CopyEndpoint, TextKey::CopyFailed, TextKey::CopyFirewallCommand, TextKey::CopyModelName, TextKey::CopyNonStreamingVariant, TextKey::CopyRequestID, TextKey::CopyRoutingKey, TextKey::CopyTheGatewayAddressAndProtocolEndpointsIntoYourClient, TextKey::Cost, TextKey::CostColumn, TextKey::CostAndResult, TextKey::CostDisplay, TextKey::CostQuota, TextKey::CreateARoutingKey, TextKey::Created, TextKey::CumulativeUsageWithinTheLogRetentionPeriodWithAQuotaSetShowsUsed, TextKey::Currency, TextKey::CurrentFixed, TextKey::Custom, TextKey::CustomAdd, TextKey::CustomProxies, TextKey::CustomProxyManagement, TextKey::CustomRequestHeaders, TextKey::CustomRequestHeadersHint, TextKey::DataDirectory, TextKey::DataOverview, TextKey::DaySummary, TextKey::Decision, TextKey::DecisionDetectionOnlyUpdatesConfiguredEndpoints, TextKey::DecisionEndpointsServeAllModels, TextKey::DecisionProtocolBinding, TextKey::DeclarativeOnlyVisionIsDerivedFromTheImageInputType, TextKey::Decode, TextKey::DecodeOutputSpeed, TextKey::DecodeSpeed, TextKey::DecodeVisibleTokensMeasuredDecodeWindowAnswerFlowWhenReasoningIs, TextKey::Default, TextKey::DefaultEndpointAddress, TextKey::DefaultEndpointAlwaysServesAllModels, TextKey::DefaultProxyConfiguration, TextKey::DefaultProxyPolicy, TextKey::Delete, TextKey::DeleteAPIKey, TextKey::DeleteModelGroup, TextKey::DeleteProvider, TextKey::DeleteProxy, TextKey::DeleteRoutingKey, TextKey::DeleteThisAPIKeyFromTheProvider, TextKey::DeleteThisModelGroupFromTheConfiguration, TextKey::DeleteThisProviderFromTheConfiguration, TextKey::DeleteThisProxy, TextKey::DeleteThisRoutingKeyClientsUsingItWillImmediatelyLoseAccess, TextKey::DescribesModelOutputsItDoesNotDetermineTheAPIOperationOrRoute, TextKey::DetectChatProtocols, TextKey::DetectDecisionEndpoints, TextKey::DetectedAt, TextKey::DetectedEndpoint, TextKey::Detecting, TextKey::DetectionResult, TextKey::DetectionResults, TextKey::DetectionResultURLModeDoesNotMatchTheEndpoint, TextKey::DetectionTime, TextKey::DevBuildDataComesFromTheRepositoryDevDirectory, TextKey::Development, TextKey::Diagnostics, TextKey::Dialogue, TextKey::DirectConnection, TextKey::Disable, TextKey::Disabled, TextKey::DisableRoutingKey, TextKey::DiscardChanges, TextKey::DisplayCurrency, TextKey::Done, TextKey::DoNotUseProxy, TextKey::Download, TextKey::DuplicateHeaderName, TextKey::Duration, TextKey::EditAPIKey, TextKey::EditEndpointAddress, TextKey::EditModel, TextKey::EditProxy, TextKey::EditRoutingKey, TextKey::EditRoutingKeyAria, TextKey::EGSmartRouter, TextKey::Empty, TextKey::Enable, TextKey::Enabled, TextKey::EnableRoutingKey, TextKey::EnableExternalGatewayToShowItsEndpoints, TextKey::EndpointActions, TextKey::EndpointAddress, TextKey::EndpointAppliedAndSaved, TextKey::EndpointModelScopeConflictsWithBindings, TextKey::EndpointModelScopeHint, TextKey::EndpointModelsMustBeASubsetOfProviderModels, TextKey::Endpoints, TextKey::EndReason, TextKey::EnterAName, TextKey::EnterANameForThisRoutingKey, TextKey::EnterAValidURL, TextKey::EnterAValidAddress, TextKey::EnterPositiveNumber, TextKey::EnterPositiveWholeNumber, TextKey::EnterRetryCountRange, TextKey::EnterWholeNumberZeroOrMore, TextKey::EnvironmentVariable, TextKey::Error, TextKey::Events, TextKey::ExecutionAttemptOrStreamEventDetailsWereNotCaptured, TextKey::ExecutionTrace, TextKey::ExitApp, TextKey::Expand, TextKey::ExpandAll, TextKey::Expiration, TextKey::ExpirationInvalid, TextKey::ExpirationIsRequired, TextKey::Expired, TextKey::Expires, TextKey::ExpiresAt, TextKey::ExponentialBackoff, TextKey::Export, TextKey::ExportCurrentConfigurationAndSQLiteDataIntoASingleJSONBackupFile, TextKey::ExportData, TextKey::ExportFailed, TextKey::Exported, TextKey::Exporting, TextKey::F, TextKey::Failed, TextKey::FailedRequests, TextKey::FailedToClearCooldown, TextKey::FailedToFetchModels, TextKey::FailureFallback, TextKey::FallbackModelsOnePerLine, TextKey::FallbackTargets, TextKey::Fastest, TextKey::FetchingModels, TextKey::FetchModels, TextKey::FileDialogUnavailable, TextKey::FillInProviderName, TextKey::FillInTheDefaultEndpointAddressBeforeDetectingProtocols, TextKey::Filter, TextKey::FilterCallLogCredential, TextKey::FilterCallLogModel, TextKey::FilterCallLogSource, TextKey::FilterCallLogStatus, TextKey::FilterCallLogStream, TextKey::FilterJSON, TextKey::FinalAttempt, TextKey::Fingerprint, TextKey::FingerprintPresets, TextKey::FirstByte, TextKey::FirstByteTime, TextKey::FirstPage, TextKey::FirstTokenTotal, TextKey::FixedKey, TextKey::FollowGlobalDefault, TextKey::FollowTheGlobalDefaultOrChooseADedicatedProxyForThisProvider, TextKey::FontAttribution, TextKey::Full, TextKey::GapBetweenAnswerCompletionAndTheProtocolTerminalFrameNotPartOfRe, TextKey::Gateway, TextKey::GatewayAddress, TextKey::GatewayEndpoint, TextKey::GatewayError, TextKey::GatewayStarting, TextKey::GatewayStatus, TextKey::Gemini, TextKey::GeminiFullModeFallsBackToBase, TextKey::GeminiGenerateContentEndpointsOnlySupportBaseURLMode, TextKey::GeminiInteractions, TextKey::GeminiInteractionsFullURLCannotIncludeAFragment, TextKey::GeminiInteractionsFullURLMustEndWithInteractions, TextKey::GetGatewayAddress, TextKey::GetModels, TextKey::GetRoutingKey, TextKey::GetStarted, TextKey::GlobalFallback, TextKey::GoToDownload, TextKey::GroupName, TextKey::HeaderName, TextKey::Headers, TextKey::HeaderValue, TextKey::Healthy, TextKey::Hide, TextKey::HideArgs, TextKey::HideRoutingKey, TextKey::High, TextKey::Host, TextKey::HostInvalidHint, TextKey::Image, TextKey::IncludedInADecisionEndpointModelScope, TextKey::Incomplete, TextKey::IncompleteReason, TextKey::Input, TextKey::InputPrice, TextKey::InputPricePlaceholder, TextKey::InputTokens, TextKey::InputTypes, TextKey::IpBlacklist, TextKey::IpBlacklistHint, TextKey::IpBlacklistInvalid, TextKey::InsteadOfRequested, TextKey::JSONRaw, TextKey::JumpToToolCall, TextKey::JumpToToolResult, TextKey::K1M, TextKey::K30d, TextKey::K30Days, TextKey::K7d, TextKey::K7Days, TextKey::K90Days, TextKey::KeepOneProviderAcrossTurnsOfTheSameSessionSoItsPromptCacheStaysW, TextKey::KeepSessionsAndPrefixesOnTheSameUpstreamToImprovePromptCacheHits, TextKey::KeepTheLastSuccessfulTargetForTheSameSessionRePickWhenItGoesUnhe, TextKey::Key, TextKey::KeyName, TextKey::KeyNameAlreadyExists, TextKey::KeyStatus, TextKey::KeyStrategy, TextKey::ExternalAccessUsesPlainHTTPEnableItOnlyOnTrustedNetworks, TextKey::ExternalAddresses, TextKey::ExternalGatewayAddress, TextKey::ExternalGatewayAddressHint, TextKey::ExternalOnly, TextKey::Last30Days, TextKey::LastChecked, TextKey::LastMonth, TextKey::LastPage, TextKey::LastUsed, TextKey::Latency, TextKey::LeaveBothEmptyForUnlimitedQuotaCostAndAllTimeTokenQuotasAreEnfor, TextKey::LeaveEmptyToAllowAllModels, TextKey::LegacyGeminiProviderTypeIsReadOnly, TextKey::Less, TextKey::Limit, TextKey::ListenAddress, TextKey::ListenAddressApplied, TextKey::LoadBalancing, TextKey::LoadBalancingWeight, TextKey::LoadingCallLogs, TextKey::LoadingDetails, TextKey::LoadMore, TextKey::LocalGatewayAddress, TextKey::LocalGatewayAddressHint, TextKey::LocalOnly, TextKey::LogDirectory, TextKey::LongContextTiers, TextKey::Low, TextKey::M, TextKey::ManageAddress, TextKey::ManageKeys, TextKey::ManagementAddress, TextKey::ManageModels, TextKey::ManageSpeedTest, TextKey::Maximize, TextKey::MaxOutputTokens, TextKey::MeasuredSpanOfTheContentS10To90NearZeroMeansTheVendorDumpedItInO, TextKey::MeasuredSpanOfThinkingContent1090DiagnosticsOnlyNotPartOfThrough, TextKey::Medium, TextKey::Messages, TextKey::Minimal, TextKey::Minimize, TextKey::Model, TextKey::ModelCapabilities, TextKey::ModelCountPlural, TextKey::ModelCountSingular, TextKey::ModelEndpoints, TextKey::ModelGroup, TextKey::ModelGroupDeleted, TextKey::ModelGroupNameAlreadyExists, TextKey::ModelGroups, TextKey::ModelHasBeenRemovedFromTheProvider, TextKey::ModelName, TextKey::ModelNameAlreadyExists, TextKey::ModelPriceNotConfigured, TextKey::ModelRestrictions, TextKey::Models, TextKey::ModelScope, TextKey::ModelsList, TextKey::More, TextKey::Name, TextKey::NameCannotContainASlash, TextKey::NamedProxiesReferencedByTheGlobalDefaultOrIndividualProviders, TextKey::NameIsRequired, TextKey::NavApiKeys, TextKey::NavCallLogDetail, TextKey::NavCallLogs, TextKey::NavManage, TextKey::NavProviders, TextKey::NavQuickstart, TextKey::NavSettings, TextKey::NavUsageStats, TextKey::NetworkProxy, TextKey::Never, TextKey::NewModelGroup, TextKey::NewProvider, TextKey::NewVersionAvailable, TextKey::NextMonth, TextKey::NextPage, TextKey::NextRetryWait, TextKey::No, TextKey::NoAPIKeysYetClickAddKeyToAddOne, TextKey::NoAvailableModels, TextKey::NoBodyCapturedBodyCaptureIsOffOrThisRecordHasNoBodyEnableItInSet, TextKey::NoCallLogs, TextKey::NoCustomHeadersYet, TextKey::NoCustomProxiesYet, TextKey::NoDataAvailableForThisMetric, TextKey::NoEndpointsYet, TextKey::NoFailedRequestsInTheSelectedRange, TextKey::NoFingerprintPresetSelected, TextKey::NoExternalAddressDetectedCheckTheHostNetworkConnection, TextKey::NoLongerExists, TextKey::NoMatchingLines, TextKey::NoMatchingMessages, TextKey::NoMatchingModelGroups, TextKey::NoMatchingModels, TextKey::NoMatchingProvidersAndModels, TextKey::NoMatchingRoutingKeys, TextKey::NoModelGroupsConfigured, TextKey::NoModelsAvailable, TextKey::NoModelsConfigured, TextKey::None, TextKey::NonStreaming, TextKey::NoPricedUsageDataAvailable, TextKey::NoProbeModelAvailableForDecisionEndpoint, TextKey::NoProvidersConfigured, TextKey::NoProviderServesThisModel, TextKey::NoProxyPresetSelected, TextKey::NoRequestBody, TextKey::NoRequestHeaders, TextKey::NoResponse, TextKey::NoResponseBody, TextKey::NoResponseHeaders, TextKey::NoRetryAttempts, TextKey::NoRoutingKeysConfigured, TextKey::NoTargetModelsYet, TextKey::NotCaptured, TextKey::NotChecked, TextKey::NotConfigured, TextKey::NoToolsDeclaredInTheRequest, TextKey::NotRouted, TextKey::NotRunning, TextKey::NotSet, TextKey::NoUnavailableModels, TextKey::NoUpstreamAttemptDetails, TextKey::NoUsageDataAvailable, TextKey::NowTheLastDay, TextKey::Observability, TextKey::Off, TextKey::OnceRequestsAreFlowingWatchThemLandInCallLogsAndUsageStats, TextKey::OnlyHttpAndHttpsURLsAreSupported, TextKey::OnlyHttpHttpsSocks5AndSocks5hAreSupported, TextKey::OnOtherComputersSetTheBaseURLToTheExternalGatewayAddressAboveAndSendARouting, TextKey::OpenAIChat, TextKey::OpenAICompatible, TextKey::OpenAIDecisions, TextKey::OpenCallLogs, TextKey::OpenFullscreenJSONViewer, TextKey::Optional, TextKey::Original, TextKey::Output, TextKey::OutputPrice, TextKey::OutputSpeed, TextKey::OutputTokens, TextKey::OutputTypes, TextKey::OverrideIndividualHeadersSuppliedByTheClientFingerprintPreset, TextKey::Overview, TextKey::PageNumber, TextKey::ParsingBody, TextKey::PassThrough, TextKey::PassThroughClientIdentity, TextKey::Password, TextKey::Paused, TextKey::PauseService, TextKey::PauseTheGatewayWithoutStoppingTheManagementPanelClientsCannotRea, TextKey::Pending, TextKey::PerDay, TextKey::PerHour, TextKey::PerMinute, TextKey::PerMonth, TextKey::PerPage, TextKey::PerWeek, TextKey::PerWindowPrefix, TextKey::PickAModelNameAndCheckTheProvidersToAddOneTargetWillBeAddedPerCh, TextKey::PickATargetAtRandomByWeightAcrossAllEnabledTargets, TextKey::PickTheFirstDayThenTheLast, TextKey::PinRequestsThatShareTheSameCacheControlPrefixToTheProviderThatSe, TextKey::Port, TextKey::PortMustBeBetween1And65535, TextKey::PrefixPinning, TextKey::PresetNameAlreadyExists, TextKey::PresetNameIsRequired, TextKey::PresetsCountFromCreationTheKeyStopsWorkingAtTheExpiryTime, TextKey::PreviousMonth, TextKey::PreviousPage, TextKey::PreviouslySelectedExternalAddressIsUnavailableUsingRecommendedInstead, TextKey::Priced, TextKey::Pricing, TextKey::PrimaryBackup, TextKey::PriorityFollowsListOrderTheHigherUpTheEarlierItIsTried, TextKey::Processing, TextKey::PromotingEndpointDropsModelScope, TextKey::ProtocolBinding, TextKey::ProtocolNotRecognizedParsedAsRawText, TextKey::Provider, TextKey::ProviderHasBeenRemoved, TextKey::ProviderName, TextKey::ProviderNameAlreadyExists, TextKey::Providers, TextKey::ProvidersCanOverrideThisPerProvider, TextKey::ProviderStatus, TextKey::ProvidersUsingThisProxyWillFallBackToTheGlobalDefault, TextKey::ProxiesToCheck, TextKey::Proxy, TextKey::ProxyAddress, TextKey::ProxyEgress, TextKey::ProxyIsReachable, TextKey::ProxyName, TextKey::ProxyServer, TextKey::ProxyServerIsRequired, TextKey::ProxySource, TextKey::ProxyTestFailed, TextKey::QueueWait, TextKey::QuickAdd, TextKey::QuickAddTargetModels, TextKey::Quickstart, TextKey::QuotaExhausted, TextKey::QuotaSettings, TextKey::Range, TextKey::Rankings, TextKey::ReadOnly, TextKey::RealtimeUpdatesConnected, TextKey::Reasoning, TextKey::ReasoningThinking, TextKey::ReasoningEffort, TextKey::ReCheck, TextKey::RecommendedExternalAddress, TextKey::ReconnectingToRealtimeUpdates, TextKey::RefreshCallLogs, TextKey::RefreshKeyStatus, TextKey::RefreshUsage, TextKey::RefreshUsageStats, TextKey::Remove, TextKey::Removed, TextKey::RemoveKey, TextKey::RemoveModel, TextKey::RemoveProvider, TextKey::RemoveRoutingKey, TextKey::RemoveTarget, TextKey::RemoveTier, TextKey::ReplayAsCURL, TextKey::Request, TextKey::RequestAndRouting, TextKey::RequestAttempts, TextKey::RequestBody, TextKey::RequestDetailSections, TextKey::RequestDuration, TextKey::RequestedModel, TextKey::RequestEndpoint, TextKey::RequestHeaders, TextKey::RequestID, TextKey::RequestInProgressBodyAndHeadersBecomeAvailableAfterCompletion, TextKey::RequestOverview, TextKey::RequestRecordNotFound, TextKey::RequestResponse, TextKey::RequestResponseDetails, TextKey::RequestSource, TextKey::RequestSourceHint, TextKey::Requests, TextKey::RequestURL, TextKey::Response, TextKey::ResponseBody, TextKey::ResponseHeaders, TextKey::ResponsePreviewTruncated, TextKey::Responses, TextKey::RestartCommand, TextKey::Restore, TextKey::Result, TextKey::ResumeService, TextKey::ResumeTheGatewayBeforeChangingItsAddress, TextKey::Retry, TextKey::RetryRequest, TextKey::RetryCount, TextKey::RetryTotal, TextKey::RoleFilter, TextKey::Roles, TextKey::RootURLEndpointPathIsAppendedClickToSwitchToFull, TextKey::RoutingKey, TextKey::RoutingKeyCreated, TextKey::RoutingKeys, TextKey::RoutingStrategy, TextKey::Running, TextKey::RunningInProgress, TextKey::RunningLabel, TextKey::S, TextKey::WeekdaySunday, TextKey::SanitizedAuthHeadersRemoved, TextKey::Save, TextKey::SavedConfiguration, TextKey::SaveEndpoint, TextKey::SavePreferencesFailed, TextKey::SearchByRequestIDModelOrKey, TextKey::SearchCallLogs, TextKey::SearchMessages, TextKey::SearchModelGroups, TextKey::SearchModels, TextKey::SearchProvidersAndModels, TextKey::SearchRoutingKeys, TextKey::Secret, TextKey::SelectAll, TextKey::SelectAModelGroupToViewDetails, TextKey::SelectAProviderToViewDetails, TextKey::SelectAtLeastOneModelForADecisionEndpoint, TextKey::SelectAtLeastOneOutputType, TextKey::SelectModel, TextKey::SentOffset, TextKey::Server, TextKey::ServiceControl, TextKey::ServiceControlIsUnavailable, TextKey::ServiceFailedToStart, TextKey::ServiceStopped, TextKey::SessionStickiness, TextKey::SessionSticky, TextKey::SetAsDefault, TextKey::SetKey, TextKey::SetPricing, TextKey::SourceExternal, TextKey::SourceExternalTooltip, TextKey::SourceLocal, TextKey::SourceLocalTooltip, TextKey::SettingsAbout, TextKey::SettingsAboutDescription, TextKey::SettingsBodyRetention, TextKey::SettingsBodyRetentionDescription, TextKey::SettingsCallLogs, TextKey::SettingsCallLogsDescription, TextKey::SettingsCaptureBodies, TextKey::SettingsCaptureBodiesDescription, TextKey::SettingsData, TextKey::SettingsDataManagement, TextKey::SettingsGateway, TextKey::SettingsGeneral, TextKey::SettingsGroupApp, TextKey::SettingsGroupConnection, TextKey::SettingsGroupRequestHandling, TextKey::SettingsLanguage, TextKey::SettingsLanguageChinese, TextKey::SettingsLanguageEnglish, TextKey::SettingsLanguageSystem, TextKey::SettingsLaunchAtLogin, TextKey::SettingsLaunchAtLoginDescription, TextKey::SettingsLogsData, TextKey::SettingsNetwork, TextKey::SettingsNumberUnits, TextKey::SettingsNumberUnitsEn, TextKey::SettingsNumberUnitsSystem, TextKey::SettingsNumberUnitsZh, TextKey::SettingsProxy, TextKey::SettingsRoutingFallback, TextKey::SettingsTheme, TextKey::SettingsThemeDark, TextKey::SettingsThemeLight, TextKey::SettingsThemeSystem, TextKey::Show, TextKey::ShowFullContent, TextKey::Showing, TextKey::ShowingFirst2000LinesOnly, TextKey::ShowingTheMostRecentNRecords, TextKey::ShowRoutingKey, TextKey::SmartConfig, TextKey::SmartConfigHint, TextKey::SmartConfigMatched, TextKey::SpeedTest, TextKey::SpeedTestSendsALightweightRequestAndDoesNotConsumeBalance, TextKey::StartCheck, TextKey::StartedAt, TextKey::StatisticsWindow, TextKey::Status, TextKey::StickyTTLSeconds, TextKey::Stopped, TextKey::StoppingService, TextKey::StopService, TextKey::StopTheServiceNowTheGatewayStopsAndClientsAreDisconnected, TextKey::StreamEvents, TextKey::Streaming, TextKey::StreamingOutput, TextKey::StreamingRequest, TextKey::StructuredOutput, TextKey::SuccessfulRequests, TextKey::SuccessRate, TextKey::Supports, TextKey::SwitchingAddress, TextKey::SwitchingGatewayAddress, TextKey::System, TextKey::SystemOne, TextKey::T, TextKey::WeekdayThursday, TextKey::TailDrain, TextKey::TargetModelPool, TextKey::Targets, TextKey::TargetsToCheck, TextKey::TerminalStateUnknown, TextKey::TestingProxy, TextKey::TestingSpeed, TextKey::TestProxy, TextKey::Text, TextKey::TheDefaultEndpointIsTheFallbackOtherEndpointsMatchTheClientProto, TextKey::TheGatewayAddressIsFixedByEnvironmentVariablesChangeTheStartupCo, TextKey::TheGatewayWillListenOnANonLoopbackAddressExternalDevicesMayConnectMak, TextKey::TheStopRequestWasAcceptedWaitingForTheProcessToExit, TextKey::Thinking, TextKey::ThinkingTime, TextKey::ThisActionIsAppliedImmediatelyToTheDraftConfigAndWillAutoSaveWit, TextKey::ThisAddressAlreadyExists, TextKey::ThisEndpointIsAlreadyTheDefault, TextKey::ThisMonth, TextKey::ThisProviderNameIsReserved, TextKey::ThisProxyPointsAtWRouterSOwnGatewayPortAndWouldLoopRequestsBack, TextKey::Time, TextKey::TimeFromRequestStartToTheUpstreamRequestGoingOutFirstTokenLatenc, TextKey::TimeToTheFirstAnswerTokenExcludesThinking, TextKey::TimingAndThroughput, TextKey::Today, TextKey::Token, TextKey::TokenQuota, TextKey::Tokens, TextKey::TokensConsumed, TextKey::TokenUsage, TextKey::ToolArgs, TextKey::ToolCall, TextKey::ToolCalling, TextKey::ToolDeclarations, TextKey::ToolResult, TextKey::TopModels, TextKey::Total, TextKey::TotalCost, TextKey::TotalTokens, TextKey::TotalWeight, TextKey::Truncated, TextKey::TryTargetsInListOrderTopFirstFallToTheNextOnFailure, TextKey::Type, TextKey::UnitsCompactEn, TextKey::UnitsCompactZh, TextKey::Unavailable, TextKey::UnavailableModels, TextKey::Unlimited, TextKey::Unnamed, TextKey::UnnamedProvider, TextKey::Unpriced, TextKey::Unused, TextKey::UpdateCheckFailed, TextKey::UpstreamEchoedModel, TextKey::UpstreamRequest, TextKey::UpstreamRequestNotCaptured, TextKey::UpstreamRequestResponseCaptured, TextKey::UpstreamResponse, TextKey::UpstreamResponseNotCaptured, TextKey::UpstreamUsageInconsistent, TextKey::UpToDate, TextKey::URLAlreadyAdded, TextKey::Usage, TextKey::UsageOverTime, TextKey::UsageTrend, TextKey::USD, TextKey::USDToCNYRate, TextKey::UseACustomProxy, TextKey::UseCustomProxy, TextKey::Used, TextKey::Username, TextKey::UseThisURL, TextKey::Vector, TextKey::VerifyConnectivity, TextKey::Video, TextKey::ViewArgsJSON, TextKey::ViewDetails, TextKey::ViewRawJSON, TextKey::ViewRequestResponseDetails, TextKey::VirtualAdapter, TextKey::VirtualAdaptersAreUsuallyReachableOnlyFromLocalVMsWSLOrContainers, TextKey::VisibleTokensMeasuredDecodeWindowHiddenReasoningRowsSubtractReas, TextKey::W, TextKey::WaitHonoredFromUpstreamRetryAfterHeader, TextKey::Warning, TextKey::Weight, TextKey::WeightMustBeAPositiveWholeNumber, TextKey::WhatToDoWhenThePrimaryModelAttemptFailsRetryItWalkAFallbackModel, TextKey::WhenEnabledTheGatewayListensOnAllInterfaces0000AndExternalDevices, TextKey::WithoutARoutingKeyTheGatewayRejectsEveryClientRequest401, TextKey::Xhigh, TextKey::Yes, TextKey::Yesterday, TextKey::YouCanViewOrCopyThisKeyAnytimeFromTheList ];
}
