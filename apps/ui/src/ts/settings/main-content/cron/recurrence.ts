/** Preserve arbitrary expressions when editing a task created through chat. */
export function readRecurrence(schedule: string): { repeat: string; time: string } {
  const [minute, hour, day, month, weekday, extra] = schedule.trim().split(/\s+/);
  if (
    minute &&
    hour &&
    /^\d{1,2}$/.test(minute) &&
    /^\d{1,2}$/.test(hour) &&
    Number(minute) < 60 &&
    Number(hour) < 24 &&
    day === "*" &&
    month === "*" &&
    ["*", "1-5", "1"].includes(weekday ?? "") &&
    extra === undefined
  ) {
    return { repeat: weekday!, time: hour.padStart(2, "0") + ":" + minute.padStart(2, "0") };
  }
  return { repeat: "custom", time: "09:00" };
}

export function writeRecurrence(repeat: string, time: string, expression: string): string {
  if (repeat === "custom") return expression.trim();
  const [hour, minute] = time.split(":");
  return [Number(minute), Number(hour), "*", "*", repeat].join(" ");
}
