package com.usagepulse.android.core

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.mapLatest

/**
 * Suspends until the polling interval has passed since [lastPollMs]. A newly selected interval
 * counts from the same poll, so it applies at once instead of after the previous one.
 */
@OptIn(ExperimentalCoroutinesApi::class)
suspend fun awaitNextPoll(intervalMs: Flow<Long>, lastPollMs: Long, clock: () -> Long) {
    intervalMs
        .distinctUntilChanged()
        .mapLatest { interval -> delay(lastPollMs + interval - clock()) }
        .first()
}
