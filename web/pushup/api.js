/* 撑住 · 后端 API 客户端
 * 平台认证位于 /api/v1/auth，撑住应用接口位于 /api/pushup/v1。
 * 所有写操作串行排队，避免同一天记录的乐观更新互相覆盖版本号。
 */
(() => {
  'use strict';

  let queue = Promise.resolve();

  function enqueue(task) {
    const run = queue.then(task, task);
    queue = run.catch(() => {});
    return run;
  }

  async function request(method, path, body) {
    let response;
    try {
      response = await fetch(path, {
        method,
        credentials: 'same-origin',
        headers: body === undefined ? undefined : { 'Content-Type': 'application/json' },
        body: body === undefined ? undefined : JSON.stringify(body),
      });
    } catch (cause) {
      const error = new Error('网络连接失败，请检查网络后重试');
      error.status = 0;
      error.cause = cause;
      throw error;
    }

    let data = null;
    const text = await response.text();
    if (text) {
      try {
        data = JSON.parse(text);
      } catch {
        data = null;
      }
    }

    if (!response.ok) {
      const detail = data && (data.detail || data.title);
      const error = new Error(detail || `请求失败（${response.status}）`);
      error.status = response.status;
      error.code = data && data.code;
      error.data = data;
      throw error;
    }
    return data;
  }

  window.PushupApi = {
    login(username, password) {
      return request('POST', '/api/v1/auth/login', { username, password });
    },
    logout() {
      return request('POST', '/api/v1/auth/logout');
    },
    me() {
      return request('GET', '/api/v1/auth/me');
    },
    updateMe(payload) {
      return request('PATCH', '/api/v1/auth/me', payload);
    },
    snapshot() {
      return request('GET', '/api/pushup/v1/snapshot');
    },
    putRecord(day, reps, expectedVersion) {
      return enqueue(() =>
        request('PUT', `/api/pushup/v1/records/${encodeURIComponent(day)}`, {
          reps,
          expectedVersion: expectedVersion === undefined ? null : expectedVersion,
        })
      );
    },
    deleteRecord(day, expectedVersion) {
      const query =
        expectedVersion === undefined || expectedVersion === null
          ? ''
          : `?expectedVersion=${encodeURIComponent(expectedVersion)}`;
      return enqueue(() =>
        request('DELETE', `/api/pushup/v1/records/${encodeURIComponent(day)}${query}`)
      );
    },
    updateSettings(dailyGoal) {
      return enqueue(() => request('PATCH', '/api/pushup/v1/settings', { dailyGoal }));
    },
    stats(month) {
      return request('GET', `/api/pushup/v1/stats?month=${encodeURIComponent(month)}`);
    },
    exportData() {
      return request('GET', '/api/pushup/v1/export');
    },
  };
})();
