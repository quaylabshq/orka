import type { Page } from "../support/test.js";

/**
 * Pauses the page's installed clock. The clock runs on until the pause reaches the page, and a
 * loaded runner has taken over 100 ms between reading the page's time and pausing it. So pause
 * 5 s past the time read, as long as an assertion waits by default. Pausing jumps the clock
 * there and fires the timers due by then once.
 */
export const pauseClock = async (page: Page) =>
  page.clock.pauseAt(await page.evaluate(() => Date.now() + 5000));
