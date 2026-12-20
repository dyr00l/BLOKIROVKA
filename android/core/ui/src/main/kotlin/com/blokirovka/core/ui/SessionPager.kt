package com.blokirovka.core.ui

import androidx.compose.foundation.pager.PagerState
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.runtime.Composable

/** Состояние сохраняется в SaveableStateHolder раздела до закрытия приложения. */
@Composable
fun rememberSessionPager(pageCount: Int): PagerState = rememberPagerState(pageCount = { pageCount })
