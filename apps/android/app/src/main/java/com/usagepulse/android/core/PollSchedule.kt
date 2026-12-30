package com.usagepulse.android.core

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.mapLatest

/**
 * Suspends until the polling interval has passed since [lastPollMs]. A newly selected interval
 * counts from the same poll, so it applies at once instead of after the previous one.
 *
 * `delay` stands still while the device sleeps but [clock] does not, so every value of [wakeUps]
 * checks the time again: a poll that became overdue meanwhile runs at once.
 */
@OptIn(ExperimentalCoroutinesApi::class)
suspend fun awaitNextPoll(
    intervalMs: Flow<Long>,
    wakeUps: Flow<*>,
    lastPollMs: Long,
    clock: () -> Long
) {
    combine(intervalMs.distinctUntilChanged(), wakeUps) { interval, _ -> interval }
        .mapLatest { interval -> delay(lastPollMs + interval - clock()) }
        .first()
}
