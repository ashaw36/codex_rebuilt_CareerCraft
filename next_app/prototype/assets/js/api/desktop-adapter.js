(function bootstrapCareerApi(global) {
  "use strict";

  class CareerApiError extends Error {
    constructor(message, details) {
      super(message);
      this.name = "CareerApiError";
      this.details = details || null;
    }
  }

  class DesktopCareerApi extends EventTarget {
    constructor() {
      super();
      this.raw = null;
      this.ready = false;
      this.pendingTasks = new Map();
      this.taskSnapshots = new Map();
      this.legacy = new Proxy({}, {
        get: (_target, method) => (...args) => {
          if (!this.ready || !this.raw) {
            const callback = args.at(-1);
            if (typeof callback === "function") {
              callback(JSON.stringify({
                success: false,
                error: "Desktop API is not ready",
              }));
            }
            return;
          }
          const target = this.raw[method];
          if (typeof target !== "function") {
            throw new CareerApiError(`Unsupported desktop API method: ${String(method)}`);
          }
          return target.apply(this.raw, args);
        },
      });
    }

    connect(rawBridge) {
      if (!rawBridge) {
        throw new CareerApiError("Python bridge is unavailable");
      }
      this.raw = rawBridge;
      this.ready = true;
      this.dispatchEvent(new CustomEvent("ready"));
      return this;
    }

    invoke(method, ...args) {
      return new Promise((resolve, reject) => {
        if (!this.ready || !this.raw) {
          reject(new CareerApiError("Desktop API is not ready"));
          return;
        }

        const target = this.raw[method];
        if (typeof target !== "function") {
          reject(new CareerApiError(`Unsupported desktop API method: ${method}`));
          return;
        }

        const callback = (rawResult) => {
          try {
            const response = typeof rawResult === "string"
              ? JSON.parse(rawResult)
              : rawResult;
            if (response && response.success === false) {
              reject(new CareerApiError(response.error || "Operation failed", response));
              return;
            }
            resolve(response);
          } catch (error) {
            reject(new CareerApiError("Invalid response from desktop API", error));
          }
        };

        try {
          target.apply(this.raw, [...args, callback]);
        } catch (error) {
          reject(new CareerApiError(`Desktop API call failed: ${method}`, error));
        }
      });
    }

    emitTaskState(task) {
      const allowedStates = new Set([
        "started",
        "progress",
        "completed",
        "failed",
        "cancelled",
      ]);
      if (!task || !allowedStates.has(task.state)) {
        throw new CareerApiError("Invalid task state", task);
      }
      this.taskSnapshots.set(task.taskId, task);
      const pending = this.pendingTasks.get(task.taskId);
      if (pending && task.state === "completed") {
        this.pendingTasks.delete(task.taskId);
        pending.resolve(task.result);
      } else if (pending && ["failed", "cancelled"].includes(task.state)) {
        this.pendingTasks.delete(task.taskId);
        pending.reject(new CareerApiError(task.error || `Task ${task.state}`, task));
      }
      this.dispatchEvent(new CustomEvent("task-state", { detail: task }));
    }

    async startTask(operation, payload) {
      const response = await this.invoke(
        "startTask",
        operation,
        JSON.stringify(payload || {}),
      );
      const task = response && response.data ? response.data : response;
      const taskId = task && task.taskId;
      if (!taskId) {
        throw new CareerApiError("Task start response did not contain a task ID", response);
      }

      return new Promise((resolve, reject) => {
        const snapshot = this.taskSnapshots.get(taskId);
        if (snapshot && snapshot.state === "completed") {
          resolve(snapshot.result);
          return;
        }
        if (snapshot && ["failed", "cancelled"].includes(snapshot.state)) {
          reject(new CareerApiError(snapshot.error || `Task ${snapshot.state}`, snapshot));
          return;
        }
        this.pendingTasks.set(taskId, { resolve, reject });
      });
    }

    cancelTask(taskId) {
      return this.invoke("cancelTask", taskId);
    }

    subscribeToTaskStates(signal) {
      if (!signal || typeof signal.connect !== "function") return;
      signal.connect((rawTask) => {
        try {
          const task = typeof rawTask === "string" ? JSON.parse(rawTask) : rawTask;
          this.emitTaskState(task);
        } catch (error) {
          console.error("Invalid task-state signal", error);
        }
      });
    }
  }

  global.CareerApiError = CareerApiError;
  global.careerApi = new DesktopCareerApi();
})(window);
