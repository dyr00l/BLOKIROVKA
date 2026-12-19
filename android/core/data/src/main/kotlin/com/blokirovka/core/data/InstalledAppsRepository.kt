package com.blokirovka.core.data

import android.content.Context
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import com.blokirovka.core.model.DefaultRules
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

data class InstalledApp(
    val packageName: String,
    val label: String,
    val isSystem: Boolean,
    val isRecommendedDirect: Boolean,
)

class InstalledAppsRepository(private val context: Context) {
    suspend fun listApps(includeSystem: Boolean = false): List<InstalledApp> =
        withContext(Dispatchers.IO) {
            val pm = context.packageManager
            val recommended = DefaultRules.recommendedDirectPackages.toHashSet()
            pm.getInstalledApplications(PackageManager.GET_META_DATA)
                .asSequence()
                .filter { it.packageName != context.packageName }
                .map { info ->
                    val sys = (info.flags and ApplicationInfo.FLAG_SYSTEM) != 0 &&
                        (info.flags and ApplicationInfo.FLAG_UPDATED_SYSTEM_APP) == 0
                    val label = runCatching { pm.getApplicationLabel(info).toString() }
                        .getOrDefault(info.packageName)
                    InstalledApp(
                        packageName = info.packageName,
                        label = label,
                        isSystem = sys,
                        isRecommendedDirect = info.packageName in recommended,
                    )
                }
                .filter { includeSystem || !it.isSystem || it.isRecommendedDirect }
                .sortedWith(
                    compareByDescending<InstalledApp> { it.isRecommendedDirect }
                        .thenBy { it.label.lowercase() },
                )
                .toList()
        }
}
