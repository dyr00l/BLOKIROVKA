package com.blokirovka.app

import android.app.Application
import android.content.ComponentName
import android.service.quicksettings.TileService
import com.blokirovka.core.data.ConfigStore
import com.blokirovka.core.data.InstalledAppsRepository
import com.blokirovka.core.data.SubscriptionFetcher
import com.blokirovka.engine.vpn.VpnController
import com.blokirovka.feature.bypass.BypassViewModel
import com.blokirovka.feature.home.HomeViewModel
import com.blokirovka.feature.settings.SettingsViewModel
import com.blokirovka.feature.vpn.VpnViewModel
import java.io.File
import java.io.PrintWriter
import java.io.StringWriter
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import org.koin.android.ext.android.inject
import org.koin.android.ext.koin.androidContext
import org.koin.core.context.startKoin
import org.koin.core.module.dsl.viewModel
import org.koin.dsl.module

private val appModule = module {
    single { ConfigStore(androidContext()) }
    single { SubscriptionFetcher() }
    single { InstalledAppsRepository(androidContext()) }
    single { VpnController(androidContext()).apply { bind() } }

    viewModel { HomeViewModel(get(), get()) }
    viewModel { BypassViewModel(get(), get()) }
    viewModel { VpnViewModel(get(), get(), get(), get()) }
    viewModel { SettingsViewModel(get(), get()) }
}

class BlokirovkaApplication : Application() {
    private val appScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    override fun onCreate() {
        super.onCreate()
        installCrashRecorder()
        startKoin {
            androidContext(this@BlokirovkaApplication)
            modules(appModule)
        }
        val configStore: ConfigStore by inject()
        val vpnController: VpnController by inject()
        appScope.launch(Dispatchers.IO) {
            runCatching { configStore.ensureDefaultRulesRevision() }
            vpnController.snapshot
                .map { it.running to it.auto }
                .distinctUntilChanged()
                .collectLatest { (running, auto) ->
                    BlokirovkaAutoWidgetProvider.refreshAll(this@BlokirovkaApplication, running, auto)
                    runCatching {
                        TileService.requestListeningState(
                            this@BlokirovkaApplication,
                            ComponentName(this@BlokirovkaApplication, BlokirovkaTileService::class.java),
                        )
                    }
                }
        }
    }

    private fun installCrashRecorder() {
        val prev = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, throwable ->
            runCatching {
                val sw = StringWriter()
                throwable.printStackTrace(PrintWriter(sw))
                File(filesDir, "last_crash.txt").writeText(
                    "Thread=${thread.name}: ${throwable.javaClass.simpleName}: ${throwable.message}\n${sw.toString().take(2000)}",
                )
            }
            prev?.uncaughtException(thread, throwable)
        }
    }
}
