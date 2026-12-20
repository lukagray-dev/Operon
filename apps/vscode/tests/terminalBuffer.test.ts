import assert from "node:assert/strict";
import test from "node:test";
import { TerminalOutputRing } from "../src/terminalBuffer";

test("TerminalOutputRing strips ANSI escapes, tracks commands, and enforces line/char caps", () => {
  const ring = new TerminalOutputRing(5, 120);
  assert.deepEqual(ring.readRecent(), {
    text: "",
    lineCount: 0,
    shellIntegrationActive: false,
  });

  ring.markShellIntegrationActive();
  ring.appendCommandHeader("cargo test");
  ring.appendChunk("\u001b[32mline 1\u001b[0m\r\nline 2\nline 3\nline 4\nline 5\n\n");
  ring.finishCommand();

  const snap = ring.readRecent(5, 120);
  assert.equal(snap.shellIntegrationActive, true);
  assert.equal(snap.lineCount, 5);
  assert.equal(snap.text, "line 1\nline 2\nline 3\nline 4\nline 5");

  const ring2 = new TerminalOutputRing(200, 260);
  ring2.appendChunk("x".repeat(400) + "\nend");
  ring2.finishCommand();
  const capped = ring2.readRecent(200, 260);
  assert.ok(capped.text.startsWith("[... earlier lines truncated ...]"));
  assert.ok(capped.text.endsWith("end"));
  assert.ok(capped.text.length <= 260);
});
