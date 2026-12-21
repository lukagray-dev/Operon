import { strict as assert } from "node:assert";
import { test } from "node:test";
import {
  readRecurrence,
  writeRecurrence,
} from "../src/ts/settings/main-content/cron/recurrence.js";

test("weekday schedules round trip from native time controls", () => {
  assert.deepEqual(readRecurrence("5 9 * * 1-5"), { repeat: "1-5", time: "09:05" });
  assert.equal(writeRecurrence("1-5", "09:05", ""), "5 9 * * 1-5");
});

test("custom schedules survive a UI edit without losing recurrence fields", () => {
  const schedule = "15,45 9-17 1 * MON";
  assert.equal(readRecurrence(schedule).repeat, "custom");
  assert.equal(writeRecurrence("custom", "09:00", schedule), schedule);
});
