package com.blokirovka.core.model

import kotlinx.serialization.Serializable

@Serializable
enum class SubState {
    OFF,
    STARTING,
    RUNNING,
    ERROR,
}

@Serializable
data class EngineSnapshot(
    val running: Boolean = false,
    val auto: Boolean = true,
    val vpnState: SubState = SubState.OFF,
    val activeServerName: String? = null,
    val activePort: Int = 0,
    val dpiState: SubState = SubState.OFF,
    val activeDpiPreset: String? = null,
    val dpiPort: Int = 0,
    val tgwsState: SubState = SubState.OFF,
    val tgwsPort: Int = 0,
    val tgwsActiveConns: Int = 0,
    val tgwsTotalConns: Long = 0L,
    val aiSmartDnsName: String? = null,
    val networkKind: String = "",
    val probeStatus: String? = null,
    val repairing: Boolean = false,
    val repairResult: String? = null,
    val repairFailed: Boolean = false,
    val healthWarning: String? = null,
    val dpiProbeResults: Map<String, Int> = emptyMap(),
    val errorMessage: String? = null,
    val logs: List<String> = emptyList(),
    val txBytes: Long = 0L,
    val rxBytes: Long = 0L,
    val lastCheckedAtMs: Long = 0L,
)

enum class EngineCommand {
    START,
    STOP,
    RELOAD,
    REPAIR,
    PROBE_SERVERS,
    PROBE_DPI,
    CLEAR_LOGS,
}
