const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");

if (typeof CustomEvent === "undefined") {
  global.CustomEvent = class CustomEvent extends Event {
    constructor(type, options) {
      super(type);
      this.detail = options && options.detail;
    }
  };
}

global.window = global;
vm.runInThisContext(
  fs.readFileSync("prototype/assets/js/api/desktop-adapter.js", "utf8"),
);

async function main() {
  const signal = {
    callback: null,
    connect(callback) { this.callback = callback; },
  };
  const bridge = {
    taskStateChanged: signal,
    getStats(callback) {
      callback(JSON.stringify({ success: true, data: { experiences: 3 } }));
    },
    startTask(operation, payload, callback) {
      assert.equal(operation, "parseJD");
      assert.deepEqual(JSON.parse(payload), { jdText: "test" });
      callback(JSON.stringify({
        success: true,
        data: { taskId: "task-1", operation },
      }));
      queueMicrotask(() => signal.callback(JSON.stringify({
        taskId: "task-1",
        operation,
        state: "completed",
        result: { jobId: "job-1" },
      })));
    },
  };

  careerApi.connect(bridge);
  careerApi.subscribeToTaskStates(signal);
  const stats = await careerApi.invoke("getStats");
  assert.equal(stats.data.experiences, 3);

  let legacyResult = null;
  careerApi.legacy.getStats((result) => { legacyResult = JSON.parse(result); });
  assert.equal(legacyResult.data.experiences, 3);

  const taskResult = await careerApi.startTask("parseJD", { jdText: "test" });
  assert.equal(taskResult.jobId, "job-1");
  console.log("desktop adapter contract ok");
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
