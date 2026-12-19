package com.blokirovka.feature.bypass

import androidx.compose.runtime.Composable
import org.koin.androidx.compose.koinViewModel

@Composable
fun BypassScreen(
    onRequestVpnStart: () -> Unit = {},
    vm: BypassViewModel = koinViewModel(),
) {
    ZapretScreen(onRequestVpnStart = onRequestVpnStart, vm = vm)
}
