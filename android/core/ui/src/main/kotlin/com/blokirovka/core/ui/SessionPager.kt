package com.blokirovka.core.ui

import androidx.compose.foundation.pager.PagerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState

/** Номер вкладки живёт в ViewModel текущей Activity, как на ПК в состоянии окна. */
@Composable
fun rememberSessionPager(
    initialPage: Int,
    pageCount: Int,
    onPageLeft: (Int) -> Unit,
): PagerState {
    val pager = remember(pageCount) {
        PagerState(currentPage = initialPage.coerceIn(0, pageCount - 1), pageCount = { pageCount })
    }
    val savePage = rememberUpdatedState(onPageLeft)
    DisposableEffect(pager) {
        onDispose { savePage.value(pager.currentPage) }
    }
    return pager
}
