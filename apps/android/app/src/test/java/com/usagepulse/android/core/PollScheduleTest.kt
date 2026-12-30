package com.usagepulse.android.core

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class PollScheduleTest {

    @Test
    fun newIntervalCountsFromTheLastPoll() = runTest {
        val interval = MutableStateFlow(300_000L)
        val waiting = async { awaitNextPoll(interval, lastPollMs = 0L) { currentTime } }
        advanceTimeBy(40_000)
        interval.value = 60_000L
        advanceTimeBy(19_000)
        assertFalse(waiting.isCompleted)
        advanceTimeBy(1_001)
        assertTrue(waiting.isCompleted)

        // The new interval has already passed: poll now.
        interval.value = 300_000L
        val overdue = async { awaitNextPoll(interval, lastPollMs = 0L) { currentTime } }
        advanceTimeBy(100_000)
        assertFalse(overdue.isCompleted)
        val changedAt = currentTime
        interval.value = 60_000L
        runCurrent()
        assertTrue(overdue.isCompleted)
        assertEquals(changedAt, currentTime)
    }
}
