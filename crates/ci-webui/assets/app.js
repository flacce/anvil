(() => {
  const $ = (s) => document.querySelector(s);
  const state = {
    token: localStorage.getItem('vci_token') || '',
    user: JSON.parse(localStorage.getItem('vci_user') || 'null'),
    view: 'all',
    jobs: [],
    activeBuildId: null,
    logEs: null,
  };

  function stripAnsi(s) {
    return s.replace(/\x1b\[[0-9;]*m/g, '');
  }

  async function api(path, opts = {}) {
    const headers = Object.assign({ 'Content-Type': 'application/json' }, opts.headers || {});
    if (state.token) headers['Authorization'] = `Bearer ${state.token}`;
    const res = await fetch(path, { ...opts, headers });
    if (res.status === 401 && !path.includes('/auth/login')) {
      logout();
      throw new Error('登录已过期');
    }
    const text = await res.text();
    const data = text ? JSON.parse(text) : null;
    if (!res.ok) throw new Error(data?.message || `HTTP ${res.status}`);
    return data;
  }

  function logout() {
    state.token = '';
    state.user = null;
    localStorage.removeItem('vci_token');
    localStorage.removeItem('vci_user');
    showAuth();
  }

  function showAuth() {
    $('#login-view').classList.toggle('hidden', !!state.token);
    $('#app-view').classList.toggle('hidden', !state.token);
    if (state.token) {
      $('#user-badge').textContent = state.user?.username || '';
      const isAdmin = state.user?.role === 'admin';
      $('#btn-new-job').classList.toggle('hidden', !isAdmin);
      $('#btn-import').classList.toggle('hidden', !isAdmin);
      refreshAll();
    }
  }

  async function refreshAll() {
    try {
      const [health, jobs] = await Promise.all([api('/api/health'), api('/api/jobs')]);
      $('#health-pill').textContent = `执行器 ${health.active_builds}/${health.max_executors} · 队列 ${health.queued_builds} · 任务 ${health.job_count}`;
      state.jobs = jobs;
      renderTabs();
      renderJobs();
    } catch (e) {
      console.error(e);
    }
  }

  function renderTabs() {
    const views = ['all', ...new Set(state.jobs.map((x) => x.job.view_name))];
    const wrap = $('#view-tabs');
    wrap.innerHTML = '';
    views.forEach((v) => {
      const btn = document.createElement('button');
      btn.className = 'tab' + (state.view === v ? ' active' : '');
      btn.textContent = v;
      btn.onclick = () => { state.view = v; renderTabs(); renderJobs(); };
      wrap.appendChild(btn);
    });
  }

  function renderJobs() {
    const grid = $('#job-grid');
    grid.innerHTML = '';
    const list = state.view === 'all' ? state.jobs : state.jobs.filter((x) => x.job.view_name === state.view);
    if (!list.length) {
      grid.innerHTML = '<div class="muted">暂无任务，管理员可点击「新建任务」或「导入 Jenkins」。</div>';
      return;
    }
    list.forEach(({ job, last_build, active_build_id }) => {
      const card = document.createElement('div');
      card.className = 'card job-card';
      const st = active_build_id ? 'running' : (last_build?.status || 'idle');
      const label = active_build_id ? '构建中' : (last_build ? `#${last_build.build_number} ${last_build.status}` : '未构建');
      card.innerHTML = `
        <div class="job-head">
          <div class="job-title" title="${job.name}">${job.name}</div>
          <span class="pill ${st}">${label}</span>
        </div>
        <div class="job-meta">
          <span>视图: ${job.view_name}</span>
          <span>类型: ${job.kind}</span>
          <span>分支: ${job.git_branch}</span>
        </div>
        <div class="job-actions">
          <button class="btn primary" data-run="${job.id}">立即构建</button>
          ${last_build ? `<button class="btn ghost" data-log="${active_build_id || last_build.id}" data-title="${job.name} #${last_build.build_number}">查看日志</button>` : ''}
        </div>
      `;
      card.querySelector('[data-run]').onclick = async () => {
        const resp = await api(`/api/jobs/${job.id}/build`, { method: 'POST', body: '{}' });
        openLog(resp.build.id, `${job.name} #${resp.build.build_number}`);
        refreshAll();
      };
      const logBtn = card.querySelector('[data-log]');
      if (logBtn) logBtn.onclick = () => openLog(logBtn.dataset.log, logBtn.dataset.title);
      grid.appendChild(card);
    });
  }

  function openLog(buildId, title) {
    closeLog();
    state.activeBuildId = buildId;
    $('#log-title').textContent = title;
    $('#log-output').textContent = '';
    $('#log-status').textContent = 'connecting';
    $('#log-status').className = 'pill running';
    $('#btn-cancel-build').classList.remove('hidden');
    $('#log-modal').classList.remove('hidden');

    const url = `/api/builds/${buildId}/events?token=${encodeURIComponent(state.token)}`;
    const es = new EventSource(url);
    state.logEs = es;
    es.onmessage = (ev) => {
      const msg = JSON.parse(ev.data);
      const out = $('#log-output');
      if (msg.type === 'line') {
        out.textContent += stripAnsi(msg.text) + '\n';
        out.scrollTop = out.scrollHeight;
      } else if (msg.type === 'done') {
        $('#log-status').textContent = `${msg.status} (${((msg.duration_ms || 0) / 1000).toFixed(1)}s)`;
        $('#log-status').className = `pill ${msg.status}`;
        $('#btn-cancel-build').classList.add('hidden');
        es.close();
        refreshAll();
      }
    };
    es.onerror = async () => {
      es.close();
      try {
        const txt = await apiText(`/api/builds/${buildId}/log`);
        $('#log-output').textContent = stripAnsi(txt);
      } catch (_) {}
      $('#btn-cancel-build').classList.add('hidden');
    };
  }

  async function apiText(path) {
    const res = await fetch(path, { headers: { Authorization: `Bearer ${state.token}` } });
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    return await res.text();
  }

  function closeLog() {
    if (state.logEs) { state.logEs.close(); state.logEs = null; }
    state.activeBuildId = null;
    $('#log-modal').classList.add('hidden');
  }

  $('#login-form').onsubmit = async (e) => {
    e.preventDefault();
    $('#login-err').textContent = '';
    try {
      const data = await api('/api/auth/login', {
        method: 'POST',
        body: JSON.stringify({ username: $('#login-user').value, password: $('#login-pass').value }),
      });
      state.token = data.token;
      state.user = data;
      localStorage.setItem('vci_token', data.token);
      localStorage.setItem('vci_user', JSON.stringify(data));
      showAuth();
    } catch (err) {
      $('#login-err').textContent = err.message;
    }
  };

  $('#btn-logout').onclick = logout;
  $('#btn-close-log').onclick = closeLog;
  $('#btn-cancel-build').onclick = async () => {
    if (state.activeBuildId) await api(`/api/builds/${state.activeBuildId}/cancel`, { method: 'POST' });
  };
  $('#btn-new-job').onclick = () => $('#job-modal').classList.remove('hidden');
  $('#btn-close-job').onclick = () => $('#job-modal').classList.add('hidden');
  $('#job-form').onsubmit = async (e) => {
    e.preventDefault();
    const f = new FormData(e.target);
    await api('/api/jobs', {
      method: 'POST',
      body: JSON.stringify({
        name: f.get('name'),
        view_name: f.get('view_name'),
        kind: f.get('kind'),
        git_url: f.get('git_url') || null,
        git_branch: f.get('git_branch') || 'dev',
        maven_args: f.get('maven_args') || null,
        shell_script: f.get('shell_script'),
        days_to_keep: Number(f.get('days_to_keep') || 7),
        num_to_keep: Number(f.get('num_to_keep') || 10),
      }),
    });
    $('#job-modal').classList.add('hidden');
    e.target.reset();
    refreshAll();
  };
  $('#btn-import').onclick = async () => {
    const jenkins_home = prompt('输入 Jenkins JENKINS_HOME 路径（如 /data/jenkins）', '/data/jenkins');
    if (!jenkins_home) return;
    const res = await api('/api/admin/import-jenkins', {
      method: 'POST',
      body: JSON.stringify({ jenkins_home, overwrite: false }),
    });
    alert(`导入 ${res.imported.length} 个，跳过 ${res.skipped.length} 个，错误 ${res.errors.length} 个`);
    refreshAll();
  };

  showAuth();
  setInterval(() => { if (state.token) refreshAll(); }, 10000);
})();
