(() => {
  const $ = (s, root = document) => root.querySelector(s);
  const $$ = (s, root = document) => Array.from(root.querySelectorAll(s));

  const state = {
    token: localStorage.getItem('anvil_token') || localStorage.getItem('vci_token') || '',
    user: JSON.parse(localStorage.getItem('anvil_user') || localStorage.getItem('vci_user') || 'null'),
    page: 'pipelines',
    view: 'all',
    statusFilter: 'all',
    activityFilter: 'all',
    layout: localStorage.getItem('anvil_layout') || 'grid',
    search: '',
    health: null,
    jobs: [],
    builds: [],
    sshTargets: [],
    notifyChannels: [],
    users: [],
    roles: [],
    editingJobId: null,
    jobFormSnapshot: '',
    editingUserId: null,
    editingChannelId: null,
    triggerJob: null,
    adminNavOpen: localStorage.getItem('anvil_admin_nav_open') === '1',
    deepLinkHandled: false,
    log: {
      buildId: null,
      jobId: null,
      jobName: '',
      buildNumber: null,
      status: '',
      es: null,
      lines: [],
      search: '',
      onlyErrors: false,
      autoscroll: true,
      elapsedTimer: null,
      startedAtMs: null,
    },
    refreshTimer: null,
  };

  function isAdmin() {
    return state.user?.role === 'admin';
  }

  function esc(str) {
    return String(str ?? '')
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;')
      .replace(/'/g, '&#39;');
  }

  function toast(msg, kind = 'info') {
    const stack = $('#toast-stack');
    const el = document.createElement('div');
    el.className = `toast ${kind}`;
    el.textContent = msg;
    stack.appendChild(el);
    setTimeout(() => {
      el.style.opacity = '0';
      el.style.transition = 'opacity 0.25s';
      setTimeout(() => el.remove(), 260);
    }, 3200);
  }

  function uiConfirm(msg, title = '确认操作') {
    return new Promise((resolve) => {
      const modal = $('#confirm-modal');
      $('#confirm-title').textContent = title;
      $('#confirm-msg').textContent = msg;
      modal.classList.remove('hidden');
      const done = (val) => {
        modal.classList.add('hidden');
        resolve(val);
      };
      $('#confirm-ok').onclick = () => done(true);
      $('#confirm-cancel').onclick = () => done(false);
      $('#confirm-close').onclick = () => done(false);
    });
  }

  function setAdminNavOpen(open) {
    state.adminNavOpen = !!open;
    localStorage.setItem('anvil_admin_nav_open', state.adminNavOpen ? '1' : '0');
    const btn = $('#btn-toggle-admin-nav');
    const body = $('#admin-nav-body');
    if (btn) btn.setAttribute('aria-expanded', state.adminNavOpen ? 'true' : 'false');
    if (body) body.classList.toggle('hidden', !state.adminNavOpen);
  }

  function fmtDuration(ms) {
    if (ms == null || Number.isNaN(ms)) return '—';
    const sec = ms / 1000;
    if (sec < 60) return `${sec.toFixed(1)}s`;
    const m = Math.floor(sec / 60);
    const s = Math.round(sec % 60);
    return `${m}m ${s}s`;
  }

  function fmtUptime(secs) {
    if (!secs && secs !== 0) return '在线';
    if (secs < 60) return `${secs}s`;
    if (secs < 3600) return `${Math.floor(secs / 60)}m`;
    const h = Math.floor(secs / 3600);
    if (h < 24) return `${h}h ${Math.floor((secs % 3600) / 60)}m`;
    return `${Math.floor(h / 24)}d ${h % 24}h`;
  }

  function fmtRelTime(iso) {
    if (!iso) return '—';
    const diff = (Date.now() - new Date(iso).getTime()) / 1000;
    if (diff < 60) return '刚刚';
    if (diff < 3600) return `${Math.floor(diff / 60)} 分钟前`;
    if (diff < 86400) return `${Math.floor(diff / 3600)} 小时前`;
    return `${Math.floor(diff / 86400)} 天前`;
  }

  function statusLabel(st) {
    return ({
      success: '成功',
      failed: '失败',
      running: '构建中',
      queued: '队列中',
      aborted: '已取消',
      idle: '未构建',
      disabled: '已禁用',
    })[st] || st;
  }

  function stripAnsi(s) {
    return String(s ?? '').replace(/\x1b\[[0-9;]*[A-Za-z]/g, '');
  }

  // Minimal safe ANSI SGR -> HTML converter (supports 16 colors, bright colors, bold/dim/underline)
  const ANSI_FG = {
    30: '#64748b', 31: '#fb7185', 32: '#4ade80', 33: '#fbbf24',
    34: '#60a5fa', 35: '#c084fc', 36: '#22d3ee', 37: '#e2e8f0',
    90: '#94a3b8', 91: '#fda4af', 92: '#86efac', 93: '#fde047',
    94: '#93c5fd', 95: '#d8b4fe', 96: '#67e8f9', 97: '#f8fafc',
  };

  function ansiToHtml(raw, highlightQuery = '') {
    const parts = String(raw ?? '').split(/(\x1b\[[0-9;]*m)/g);
    let fg = null;
    let bold = false;
    let dim = false;
    let underline = false;
    let out = '';

    const wrapText = (txt) => {
      if (!txt) return '';
      let escaped = esc(txt);
      if (highlightQuery) {
        const qEsc = highlightQuery.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
        escaped = escaped.replace(new RegExp(`(${qEsc})`, 'gi'), '<mark class="hl">$1</mark>');
      }
      const styles = [];
      if (fg) styles.push(`color:${fg}`);
      if (bold) styles.push('font-weight:700');
      if (dim) styles.push('opacity:0.65');
      if (underline) styles.push('text-decoration:underline');
      return styles.length ? `<span style="${styles.join(';')}">${escaped}</span>` : escaped;
    };

    for (const part of parts) {
      if (/^\x1b\[[0-9;]*m$/.test(part)) {
        const codes = part.slice(2, -1).split(';').map((n) => parseInt(n || '0', 10));
        for (const c of codes) {
          if (c === 0) { fg = null; bold = false; dim = false; underline = false; }
          else if (c === 1) bold = true;
          else if (c === 2) dim = true;
          else if (c === 4) underline = true;
          else if (c === 22) { bold = false; dim = false; }
          else if (c === 24) underline = false;
          else if (c === 39) fg = null;
          else if (ANSI_FG[c]) fg = ANSI_FG[c];
        }
      } else {
        out += wrapText(part);
      }
    }
    return out;
  }

  function classifyLine(plain) {
    if (/(ERROR|FAILED|FAILURE|FATAL|Exception|Traceback|BUILD FAILURE|exit code [1-9])/i.test(plain)) return 'is-error';
    if (/(WARN|WARNING|DEPRECATED)/i.test(plain)) return 'is-warn';
    return '';
  }

  async function api(path, opts = {}) {
    const headers = Object.assign({ 'Content-Type': 'application/json' }, opts.headers || {});
    if (state.token) headers['Authorization'] = `Bearer ${state.token}`;
    const res = await fetch(path, { ...opts, headers });
    if (res.status === 401 && !path.includes('/auth/login')) {
      logout(true);
      throw new Error('登录已过期，请重新登录');
    }
    const text = await res.text();
    let data = null;
    if (text) {
      try { data = JSON.parse(text); } catch (_) { data = text; }
    }
    if (!res.ok) {
      const msg = (data && typeof data === 'object' && (data.message || data.error)) || `HTTP ${res.status}`;
      throw new Error(msg);
    }
    return data;
  }

  async function apiText(path) {
    const res = await fetch(path, { headers: { Authorization: `Bearer ${state.token}` } });
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    return await res.text();
  }

  function saveAuth(data) {
    state.token = data.token;
    state.user = data;
    localStorage.setItem('anvil_token', data.token);
    localStorage.setItem('anvil_user', JSON.stringify(data));
    localStorage.removeItem('vci_token');
    localStorage.removeItem('vci_user');
  }

  function logout(silent = false) {
    state.token = '';
    state.user = null;
    localStorage.removeItem('anvil_token');
    localStorage.removeItem('anvil_user');
    localStorage.removeItem('vci_token');
    localStorage.removeItem('vci_user');
    closeLog();
    if (state.refreshTimer) { clearInterval(state.refreshTimer); state.refreshTimer = null; }
    showAuth();
    if (!silent) toast('已退出登录');
  }

  function showAuth() {
    $('#login-view').classList.toggle('hidden', !!state.token);
    $('#app-view').classList.toggle('hidden', !state.token);
    if (!state.token) return;

    const uname = state.user?.username || 'user';
    $('#user-name').textContent = uname;
    $('#user-avatar').textContent = uname.slice(0, 1).toUpperCase();
    $('#user-role').textContent = isAdmin() ? '管理员' : '普通用户';
    $('#admin-nav-group').classList.toggle('hidden', !isAdmin());
    $('#btn-new-job').classList.toggle('hidden', !isAdmin());
    $('#btn-manage-views').classList.toggle('hidden', !isAdmin());
    setAdminNavOpen(state.adminNavOpen);

    setLayout(state.layout);
    navigate('pipelines');
    refreshAll().then(() => {
      if (!state.deepLinkHandled) {
        state.deepLinkHandled = true;
        const bid = new URLSearchParams(window.location.search).get('build');
        if (bid) openLog({ buildId: bid, jobId: null, jobName: '构建日志', buildNumber: null, status: 'running' });
      }
    });
    if (state.refreshTimer) clearInterval(state.refreshTimer);
    state.refreshTimer = setInterval(() => {
      if (state.token && document.visibilityState === 'visible') refreshCore();
    }, 8000);
  }

  function navigate(page) {
    if (['ssh', 'users', 'settings'].includes(page) && !isAdmin()) page = 'pipelines';
    state.page = page;
    $$('.nav-item').forEach((b) => b.classList.toggle('active', b.dataset.page === page));
    $$('.page').forEach((s) => s.classList.toggle('hidden', s.id !== `page-${page}`));
    $('#sidebar').classList.remove('open');

    if (page === 'activity') loadActivity();
    if (page === 'ssh') loadSshTargets();
    if (page === 'users') loadUsersAndRoles();
    if (page === 'settings') loadSettingsPage();
  }

  function setLayout(layout) {
    state.layout = layout;
    localStorage.setItem('anvil_layout', layout);
    $$('[data-layout]').forEach((b) => b.classList.toggle('active', b.dataset.layout === layout));
    renderJobs();
  }

  async function refreshCore() {
    try {
      const [health, jobs] = await Promise.all([api('/api/health'), api('/api/jobs')]);
      state.health = health;
      state.jobs = jobs;
      renderHealth();
      renderKpis();
      renderViewTabs();
      renderJobs();
      if (state.page === 'activity') loadActivity();
    } catch (e) {
      console.error(e);
    }
  }

  async function refreshAll() {
    await refreshCore();
    if (isAdmin()) {
      try {
        const [ssh, ch] = await Promise.all([api('/api/admin/ssh-targets'), api('/api/admin/notify-channels')]);
        state.sshTargets = ssh;
        state.notifyChannels = ch;
      } catch (_) {}
    }
    if (state.page === 'ssh') renderSshTargets();
    if (state.page === 'users') loadUsersAndRoles();
    if (state.page === 'settings') loadSettingsPage();
  }

  function renderHealth() {
    const h = state.health;
    if (!h) return;
    $('#side-version').textContent = `v${h.version}`;
    $('#nav-job-count').textContent = h.job_count;
    $('#nav-active-dot').classList.toggle('hidden', h.active_builds + h.queued_builds === 0);
    $('#exec-ratio').textContent = `${h.active_builds}/${h.max_executors}`;
    const pct = h.max_executors ? Math.min(100, Math.round((h.active_builds / h.max_executors) * 100)) : 0;
    $('#exec-bar').style.width = `${pct}%`;
    $('#exec-sub').textContent = `队列 ${h.queued_builds} · 运行中 ${h.active_builds}`;
    $('#uptime-text').textContent = `运行 ${fmtUptime(h.uptime_secs)}`;
  }

  function renderKpis() {
    const total = state.jobs.length;
    const enabled = state.jobs.filter((x) => x.job.enabled).length;
    const running = state.health?.active_builds ?? state.jobs.filter((x) => x.active_build_id).length;
    const queued = state.health?.queued_builds ?? 0;
    const withBuild = state.jobs.filter((x) => x.last_build);
    const succ = withBuild.filter((x) => x.last_build.status === 'success').length;
    const failed = withBuild.filter((x) => x.last_build.status === 'failed').length;
    const rate = withBuild.length ? `${Math.round((succ / withBuild.length) * 100)}%` : '—';

    $('#kpi-total').textContent = total;
    $('#kpi-enabled').textContent = `已启用 ${enabled} · 禁用 ${total - enabled}`;
    $('#kpi-running').textContent = running;
    $('#kpi-queue').textContent = `队列等待 ${queued}`;
    $('#kpi-rate').textContent = rate;
    $('#kpi-success').textContent = `成功 ${succ} / ${withBuild.length} 个有记录任务`;
    $('#kpi-failed').textContent = failed;
    $('#kpi-failed-sub').textContent = failed > 0 ? '点击状态筛选可快速定位' : '全部正常';
  }

  function renderViewTabs() {
    const views = ['all', ...new Set(state.jobs.map((x) => x.job.view_name).filter(Boolean))];
    if (!views.includes(state.view)) state.view = 'all';
    const wrap = $('#view-tabs');
    wrap.innerHTML = views.map((v) => {
      const count = v === 'all' ? state.jobs.length : state.jobs.filter((x) => x.job.view_name === v).length;
      return `<button class="pill-tab${state.view === v ? ' active' : ''}" data-view="${esc(v)}">${esc(v)} <span class="mono muted">${count}</span></button>`;
    }).join('');
    $$('.pill-tab', wrap).forEach((btn) => {
      btn.onclick = () => {
        state.view = btn.dataset.view;
        renderViewTabs();
        renderJobs();
      };
    });
  }

  function jobEffectiveStatus(item) {
    if (!item.job.enabled) return 'disabled';
    if (item.active_build_id) return 'running';
    return item.last_build?.status || 'idle';
  }

  function filteredJobs() {
    const q = state.search.trim().toLowerCase();
    return state.jobs.filter((item) => {
      if (state.view !== 'all' && item.job.view_name !== state.view) return false;
      const st = jobEffectiveStatus(item);
      if (state.statusFilter !== 'all' && st !== state.statusFilter) return false;
      if (q) {
        const hay = `${item.job.name} ${item.job.view_name} ${item.job.git_branch} ${item.job.description} ${item.job.kind}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }

  function renderJobs() {
    const container = $('#job-container');
    const list = filteredJobs();
    if (!list.length) {
      container.className = 'job-grid';
      container.innerHTML = `<div class="empty-state">没有匹配的任务${isAdmin() ? '，可点击右上角「+ 新建任务」或前往「通知与导入」从 Jenkins 导入。' : '。'}</div>`;
      return;
    }

    if (state.layout === 'table') {
      container.className = 'panel';
      container.innerHTML = `
        <div class="table-wrap">
          <table class="data-table">
            <thead>
              <tr>
                <th>状态</th>
                <th>任务名称</th>
                <th>视图</th>
                <th>类型</th>
                <th>分支</th>
                <th>最近构建</th>
                <th>耗时</th>
                <th class="right">操作</th>
              </tr>
            </thead>
            <tbody>
              ${list.map((item) => {
                const { job, last_build, active_build_id } = item;
                const st = jobEffectiveStatus(item);
                const pillText = active_build_id ? '构建中' : (last_build ? `#${last_build.build_number} ${statusLabel(last_build.status)}` : statusLabel(st));
                return `
                  <tr>
                    <td><span class="status-pill ${st}">${esc(pillText)}</span></td>
                    <td>
                      <div style="font-weight:600;color:var(--text)">${esc(job.name)}</div>
                      ${job.description ? `<div class="muted xs table-desc" title="${esc(job.description)}">${esc(job.description)}</div>` : ''}
                    </td>
                    <td><span class="meta-chip${isAdmin() ? ' editable' : ''}" ${isAdmin() ? `data-act="quick-view" data-id="${job.id}" title="点击快速修改视图"` : ''}>${esc(job.view_name)}</span></td>
                    <td><span class="meta-chip kind-${esc(job.kind)}">${esc(job.kind)}</span></td>
                    <td class="mono xs">${esc(job.git_branch || '—')}</td>
                    <td class="xs muted">${last_build ? `${esc(last_build.triggered_by)} · ${fmtRelTime(last_build.created_at)}` : '—'}</td>
                    <td class="mono xs">${last_build ? fmtDuration(last_build.duration_ms) : '—'}</td>
                    <td class="right">
                      <div class="row-actions">
                        <button class="btn primary xs" data-act="run" data-id="${job.id}" ${!job.enabled ? 'disabled' : ''}>构建</button>
                        ${(active_build_id || last_build) ? `<button class="btn ghost xs" data-act="log" data-id="${job.id}">日志</button>` : ''}
                        <button class="btn ghost xs" data-act="history" data-id="${job.id}">历史</button>
                        ${isAdmin() ? `<button class="btn ghost xs" data-act="edit" data-id="${job.id}">编辑</button>` : ''}
                      </div>
                    </td>
                  </tr>`;
              }).join('')}
            </tbody>
          </table>
        </div>`;
    } else {
      container.className = 'job-grid';
      container.innerHTML = list.map((item) => {
        const { job, last_build, active_build_id } = item;
        const st = jobEffectiveStatus(item);
        const pillText = active_build_id ? '构建中' : (last_build ? `#${last_build.build_number} ${statusLabel(last_build.status)}` : statusLabel(st));
        return `
          <article class="job-card${job.enabled ? '' : ' is-disabled'}">
            <div class="job-card-head">
              <div class="job-title-wrap">
                <div class="job-title" title="${esc(job.name)}">${esc(job.name)}</div>
                <div class="job-desc" title="${esc(job.description || job.git_url || '')}">${esc(job.description || job.git_url || '纯 Shell / 运维脚本')}</div>
              </div>
              <span class="status-pill ${st}">${esc(pillText)}</span>
            </div>
            <div class="job-meta-row">
              <span class="meta-chip kind-${esc(job.kind)}">${esc(job.kind)}</span>
              <span class="meta-chip${isAdmin() ? ' editable' : ''}" ${isAdmin() ? `data-act="quick-view" data-id="${job.id}" title="点击快速修改视图"` : ''}>${esc(job.view_name)}</span>
              ${job.git_url ? `<span class="meta-chip">${esc(job.git_branch)}</span>` : ''}
              ${job.params?.length ? `<span class="meta-chip">参数 ${job.params.length}</span>` : ''}
              ${job.ssh_target_id ? `<span class="meta-chip">SSH</span>` : ''}
            </div>
            <div class="job-last-row">
              <span>${last_build ? `${esc(last_build.triggered_by)} · ${fmtRelTime(last_build.created_at)}` : '尚未执行过构建'}</span>
              <span class="mono">${last_build ? fmtDuration(last_build.duration_ms) : ''}</span>
            </div>
            <div class="job-actions">
              <button class="btn primary sm" data-act="run" data-id="${job.id}" ${!job.enabled ? 'disabled' : ''}>立即构建</button>
              ${(active_build_id || last_build) ? `<button class="btn ghost sm" data-act="log" data-id="${job.id}">日志</button>` : ''}
              <button class="btn ghost sm" data-act="history" data-id="${job.id}">历史</button>
              <div class="spacer"></div>
              ${isAdmin() ? `<button class="icon-btn" title="编辑任务" data-act="edit" data-id="${job.id}">
                <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8"><path d="M12 20h9M16.5 3.5a2.1 2.1 0 013 3L7 19l-4 1 1-4L16.5 3.5z"/></svg>
              </button>` : ''}
            </div>
          </article>`;
      }).join('');
    }

    $$('[data-act]', container).forEach((btn) => {
      btn.onclick = (e) => {
        e.stopPropagation();
        const id = btn.dataset.id;
        const item = state.jobs.find((x) => x.job.id === id);
        if (!item) return;
        const act = btn.dataset.act;
        if (act === 'run') openBuildTrigger(item.job);
        if (act === 'log') {
          const bId = item.active_build_id || item.last_build?.id;
          const bNum = item.active_build_id ? null : item.last_build?.build_number;
          if (bId) openLog({ buildId: bId, jobId: item.job.id, jobName: item.job.name, buildNumber: bNum, status: item.active_build_id ? 'running' : item.last_build.status });
        }
        if (act === 'history') openHistory(item.job);
        if (act === 'edit') openJobDrawer(item.job);
        if (act === 'quick-view') quickSwitchJobView(item.job);
      };
    });
  }

  // Trigger Build Modal
  function openBuildTrigger(job) {
    state.triggerJob = job;
    $('#build-modal-title').textContent = `构建 · ${job.name}`;
    $('#build-branch-input').value = job.git_branch || '';
    const wrap = $('#build-params-fields');
    if (job.params?.length) {
      wrap.innerHTML = job.params.map((p) => `
        <div class="field">
          <label>${esc(p.name)}${p.description ? ` <span class="muted">· ${esc(p.description)}</span>` : ''}</label>
          <input type="text" data-param-name="${esc(p.name)}" value="${esc(p.default_value || '')}" />
        </div>`).join('');
    } else {
      wrap.innerHTML = '<div class="muted xs">该任务未定义额外参数，可直接开始构建。</div>';
    }
    $('#build-modal').classList.remove('hidden');
  }

  async function submitBuildTrigger(e) {
    e.preventDefault();
    const job = state.triggerJob;
    if (!job) return;
    const params = {};
    $$('[data-param-name]', $('#build-params-fields')).forEach((inp) => {
      params[inp.dataset.paramName] = inp.value;
    });
    const branch = $('#build-branch-input').value.trim() || null;
    try {
      const resp = await api(`/api/jobs/${job.id}/build`, {
        method: 'POST',
        body: JSON.stringify({ git_branch: branch, params }),
      });
      $('#build-modal').classList.add('hidden');
      toast(`已触发 ${job.name} #${resp.build.build_number}`, 'ok');
      openLog({
        buildId: resp.build.id,
        jobId: job.id,
        jobName: job.name,
        buildNumber: resp.build.build_number,
        status: resp.build.status,
      });
      refreshCore();
    } catch (err) {
      toast(err.message, 'err');
    }
  }

  // Job Create / Edit Drawer
  function renderParamEditorRow(p = { name: '', default_value: '', description: '' }) {
    const row = document.createElement('div');
    row.className = 'param-row';
    row.innerHTML = `
      <input type="text" placeholder="参数名" data-k="name" value="${esc(p.name)}" />
      <input type="text" placeholder="默认值" data-k="default_value" value="${esc(p.default_value)}" />
      <input type="text" placeholder="说明（可选）" data-k="description" value="${esc(p.description)}" />
      <button type="button" class="icon-btn" title="删除参数">✕</button>`;
    row.querySelector('button').onclick = () => row.remove();
    return row;
  }

  async function openJobDrawer(job = null) {
    state.editingJobId = job ? job.id : null;
    const form = $('#job-form');
    form.reset();
    $('#job-drawer-title').textContent = job ? `编辑任务 · ${job.name}` : '新建任务';
    $('#job-drawer-sub').textContent = job ? `ID: ${job.id}` : '配置流水线源码、构建脚本与通知策略';
    $('#btn-delete-job').classList.toggle('hidden', !job);

    if (isAdmin()) {
      try {
        const [ssh, ch] = await Promise.all([
          state.sshTargets.length ? Promise.resolve(state.sshTargets) : api('/api/admin/ssh-targets'),
          api('/api/admin/notify-channels'),
        ]);
        state.sshTargets = ssh;
        state.notifyChannels = ch;
      } catch (_) {}
    }
    const sel = $('#job-ssh-select');
    sel.innerHTML = `<option value="">不发布到远程 SSH</option>` +
      state.sshTargets.map((t) => `<option value="${esc(t.id)}">${esc(t.name)} (${esc(t.username)}@${esc(t.host)}:${t.port})</option>`).join('');

    // Quick view chips
    const viewChips = $('#job-view-chips');
    const existingViews = [...new Set(state.jobs.map((x) => x.job.view_name).filter(Boolean))];
    viewChips.innerHTML = existingViews.map((v) => `<button type="button" class="quick-chip" data-chip-view="${esc(v)}">${esc(v)}</button>`).join('');
    $$('[data-chip-view]', viewChips).forEach((btn) => {
      btn.onclick = () => {
        $('#job-view-input').value = btn.dataset.chipView;
        $$('[data-chip-view]', viewChips).forEach((b) => b.classList.toggle('active', b === btn));
      };
    });

    // Multi-channel notification picker
    const chWrap = $('#job-notify-channels');
    const selectedIds = new Set(job?.notify_channel_ids || []);
    if (state.notifyChannels.length) {
      chWrap.innerHTML = state.notifyChannels.map((c) => `
        <label class="channel-opt">
          <input type="checkbox" class="chk-dark" data-ch-id="${esc(c.id)}" ${selectedIds.has(c.id) ? 'checked' : ''} />
          <span>${esc(c.name)}</span>
          <span class="muted xs">${esc(c.kind)}${c.is_default ? ' · 默认' : ''}${!c.enabled ? ' · 停用' : ''}</span>
        </label>`).join('');
    } else {
      chWrap.innerHTML = '<span class="muted xs">尚未创建通知渠道，可前往「系统管理 → 通知与导入」添加</span>';
    }

    const paramsWrap = $('#job-params-list');
    paramsWrap.innerHTML = '';

    if (job) {
      form.name.value = job.name || '';
      form.view_name.value = job.view_name || 'all';
      form.kind.value = job.kind || 'shell';
      form.enabled.checked = job.enabled !== false;
      form.description.value = job.description || '';
      form.git_url.value = job.git_url || '';
      form.git_branch.value = job.git_branch || 'dev';
      form.ssh_target_id.value = job.ssh_target_id || '';
      form.maven_args.value = job.maven_args || '';
      form.shell_script.value = job.shell_script || '';
      form.days_to_keep.value = job.days_to_keep ?? 7;
      form.num_to_keep.value = job.num_to_keep ?? 10;
      form.timeout_secs.value = job.timeout_secs ?? 1800;
      form.wx_notify.checked = job.wx_notify !== false;
      form.wx_webhook.value = job.wx_webhook || '';
      (job.params || []).forEach((p) => paramsWrap.appendChild(renderParamEditorRow(p)));
    } else {
      form.view_name.value = state.view === 'all' ? 'backend' : state.view;
      form.enabled.checked = true;
      form.wx_notify.checked = true;
    }

    state.jobFormSnapshot = snapshotJobForm();
    $('#job-drawer').classList.remove('hidden');
  }

  function snapshotJobForm() {
    const form = $('#job-form');
    const params = $$('.param-row', $('#job-params-list')).map((row) => ({
      name: row.querySelector('[data-k="name"]').value.trim(),
      default_value: row.querySelector('[data-k="default_value"]').value,
      description: row.querySelector('[data-k="description"]').value.trim(),
    }));
    const chIds = $$('[data-ch-id]:checked', $('#job-notify-channels')).map((el) => el.dataset.chId).sort();
    return JSON.stringify({
      name: form.name.value,
      view_name: form.view_name.value,
      description: form.description.value,
      kind: form.kind.value,
      enabled: form.enabled.checked,
      git_url: form.git_url.value,
      git_branch: form.git_branch.value,
      maven_args: form.maven_args.value,
      shell_script: form.shell_script.value,
      ssh_target_id: form.ssh_target_id.value,
      days_to_keep: form.days_to_keep.value,
      num_to_keep: form.num_to_keep.value,
      timeout_secs: form.timeout_secs.value,
      wx_notify: form.wx_notify.checked,
      wx_webhook: form.wx_webhook.value,
      params,
      chIds,
    });
  }

  async function requestCloseJobDrawer() {
    const dirty = state.jobFormSnapshot && snapshotJobForm() !== state.jobFormSnapshot;
    if (dirty && !(await uiConfirm('当前任务有未保存的修改，确定放弃修改并关闭吗？', '放弃未保存修改'))) {
      return;
    }
    state.jobFormSnapshot = '';
    $('#job-drawer').classList.add('hidden');
  }

  async function saveJob(e) {
    e.preventDefault();
    const form = e.target;
    const params = $$('.param-row', $('#job-params-list'))
      .map((row) => ({
        name: row.querySelector('[data-k="name"]').value.trim(),
        default_value: row.querySelector('[data-k="default_value"]').value,
        description: row.querySelector('[data-k="description"]').value.trim(),
      }))
      .filter((p) => p.name);

    const payload = {
      name: form.name.value.trim(),
      view_name: form.view_name.value.trim() || 'all',
      description: form.description.value.trim(),
      kind: form.kind.value,
      enabled: form.enabled.checked,
      git_url: form.git_url.value.trim() || null,
      git_branch: form.git_branch.value.trim() || 'dev',
      maven_args: form.maven_args.value.trim() || null,
      shell_script: form.shell_script.value,
      ssh_target_id: form.ssh_target_id.value || null,
      params,
      days_to_keep: Number(form.days_to_keep.value || 7),
      num_to_keep: Number(form.num_to_keep.value || 10),
      timeout_secs: Number(form.timeout_secs.value || 1800),
      wx_notify: form.wx_notify.checked,
      wx_webhook: form.wx_webhook.value.trim() || null,
      notify_channel_ids: $$('[data-ch-id]:checked', $('#job-notify-channels')).map((el) => el.dataset.chId),
    };

    try {
      if (state.editingJobId) {
        await api(`/api/jobs/${state.editingJobId}`, { method: 'PUT', body: JSON.stringify(payload) });
        toast(`任务 ${payload.name} 已更新`, 'ok');
      } else {
        await api('/api/jobs', { method: 'POST', body: JSON.stringify(payload) });
        toast(`任务 ${payload.name} 已创建`, 'ok');
      }
      state.jobFormSnapshot = '';
      $('#job-drawer').classList.add('hidden');
      refreshCore();
    } catch (err) {
      toast(err.message, 'err');
    }
  }

  async function deleteCurrentJob() {
    if (!state.editingJobId) return;
    const item = state.jobs.find((x) => x.job.id === state.editingJobId);
    if (!(await uiConfirm(`确定删除任务「${item?.job.name || ''}」？该操作不可恢复。`, '删除任务'))) return;
    try {
      await api(`/api/jobs/${state.editingJobId}`, { method: 'DELETE' });
      $('#job-drawer').classList.add('hidden');
      toast('任务已删除', 'ok');
      refreshCore();
    } catch (err) {
      toast(err.message, 'err');
    }
  }

  // Quick & Batch View Management
  function quickSwitchJobView(job) {
    openViewsDrawer(job.id, job.view_name);
  }

  function openViewsDrawer(preselectJobId = null, prefillTarget = '') {
    const renameWrap = $('#views-rename-list');
    const views = [...new Set(state.jobs.map((x) => x.job.view_name).filter(Boolean))];
    renameWrap.innerHTML = views.map((v) => {
      const count = state.jobs.filter((x) => x.job.view_name === v).length;
      return `
        <div class="view-rename-row">
          <input type="text" data-old-view="${esc(v)}" value="${esc(v)}" />
          <span class="muted xs mono">${count} 个任务</span>
          <button type="button" class="btn ghost xs" data-rename-btn="${esc(v)}">重命名</button>
          <button type="button" class="btn danger xs" data-del-view-btn="${esc(v)}">删除</button>
        </div>`;
    }).join('') || '<div class="muted xs">暂无视图</div>';

    $$('[data-rename-btn]', renameWrap).forEach((btn) => {
      btn.onclick = async () => {
        const from = btn.dataset.renameBtn;
        const input = renameWrap.querySelector(`input[data-old-view="${CSS.escape(from)}"]`);
        const to = input?.value.trim();
        if (!to || to === from) return;
        try {
          const res = await api('/api/admin/views/rename', { method: 'POST', body: JSON.stringify({ from, to }) });
          toast(`已将「${from}」重命名为「${to}」（${res.updated} 个任务）`, 'ok');
          if (state.view === from) state.view = to;
          await refreshCore();
          openViewsDrawer();
        } catch (err) { toast(err.message, 'err'); }
      };
    });

    $$('[data-del-view-btn]', renameWrap).forEach((btn) => {
      btn.onclick = async () => {
        const from = btn.dataset.delViewBtn;
        const count = state.jobs.filter((x) => x.job.view_name === from).length;
        const fallback = from === 'ungrouped' ? 'ops' : 'ungrouped';
        const ok = await uiConfirm(`确定删除视图「${from}」？该视图下的 ${count} 个任务将自动移至「${fallback}」。`, '删除视图');
        if (!ok) return;
        try {
          await api('/api/admin/views/rename', { method: 'POST', body: JSON.stringify({ from, to: fallback }) });
          toast(`已删除视图「${from}」，${count} 个任务已移至「${fallback}」`, 'ok');
          if (state.view === from) state.view = 'all';
          await refreshCore();
          openViewsDrawer();
        } catch (err) { toast(err.message, 'err'); }
      };
    });

    $('#batch-target-view').value = prefillTarget || (state.view === 'all' ? '' : state.view);
    const listWrap = $('#batch-jobs-list');
    listWrap.innerHTML = state.jobs.map(({ job }) => `
      <label class="batch-job-item">
        <input type="checkbox" class="chk-dark" data-batch-job="${esc(job.id)}" ${preselectJobId === job.id ? 'checked' : ''} />
        <span class="batch-job-name" title="${esc(job.name)}">${esc(job.name)}</span>
        <span class="meta-chip">${esc(job.view_name)}</span>
      </label>`).join('');
    const updateCount = () => {
      $('#batch-selected-count').textContent = `已选 ${$$('[data-batch-job]:checked', listWrap).length} 个`;
    };
    $$('[data-batch-job]', listWrap).forEach((cb) => { cb.onchange = updateCount; });
    updateCount();

    $('#views-drawer').classList.remove('hidden');
  }

  // Build History Drawer
  async function openHistory(job) {
    $('#history-title').textContent = `构建历史 · ${job.name}`;
    $('#history-sub').textContent = `${job.view_name} · ${job.git_branch || 'shell'}`;
    $('#history-run-btn').onclick = () => {
      $('#history-drawer').classList.add('hidden');
      openBuildTrigger(job);
    };
    const list = $('#history-list');
    list.innerHTML = '<div class="log-empty">加载中...</div>';
    $('#history-drawer').classList.remove('hidden');

    try {
      const builds = await api(`/api/jobs/${job.id}/builds?limit=50`);
      if (!builds.length) {
        list.innerHTML = '<div class="log-empty">暂无构建记录</div>';
        return;
      }
      list.innerHTML = builds.map((b) => `
        <div class="history-item" data-bid="${b.id}" data-bnum="${b.build_number}" data-bst="${b.status}">
          <span class="status-pill ${b.status}">${esc(statusLabel(b.status))}</span>
          <div class="history-main">
            <div class="history-title">
              <span class="mono">#${b.build_number}</span>
              <span class="muted xs">${esc(b.git_branch || '')}</span>
              ${b.git_commit ? `<span class="meta-chip">${esc(b.git_commit.slice(0, 7))}</span>` : ''}
            </div>
            <div class="history-meta">${esc(b.triggered_by)} (${esc(b.trigger_source)}) · ${fmtRelTime(b.created_at)} · ${fmtDuration(b.duration_ms)}</div>
          </div>
          <span class="muted xs">查看日志 ›</span>
        </div>`).join('');
      $$('.history-item', list).forEach((el) => {
        el.onclick = () => openLog({
          buildId: el.dataset.bid,
          jobId: job.id,
          jobName: job.name,
          buildNumber: Number(el.dataset.bnum),
          status: el.dataset.bst,
        });
      });
    } catch (err) {
      list.innerHTML = `<div class="log-empty">${esc(err.message)}</div>`;
    }
  }

  // Activity Page
  async function loadActivity() {
    const tbody = $('#activity-tbody');
    try {
      state.builds = await api('/api/builds?limit=60');
      renderActivity();
    } catch (err) {
      tbody.innerHTML = `<tr><td colspan="8" class="muted" style="text-align:center;padding:28px">${esc(err.message)}</td></tr>`;
    }
  }

  function renderActivity() {
    const tbody = $('#activity-tbody');
    const q = state.search.trim().toLowerCase();
    const list = state.builds.filter((b) => {
      if (state.activityFilter !== 'all' && b.status !== state.activityFilter) return false;
      if (q && !`${b.job_name} ${b.git_branch || ''} ${b.triggered_by}`.toLowerCase().includes(q)) return false;
      return true;
    });
    if (!list.length) {
      tbody.innerHTML = '<tr><td colspan="8" class="muted" style="text-align:center;padding:30px">暂无构建活动</td></tr>';
      return;
    }
    tbody.innerHTML = list.map((b) => `
      <tr class="clickable" data-bid="${b.id}">
        <td><span class="status-pill ${b.status}">${esc(statusLabel(b.status))}</span></td>
        <td style="font-weight:600;color:var(--text)">${esc(b.job_name)}</td>
        <td class="mono">#${b.build_number}</td>
        <td class="mono xs">${esc(b.git_branch || '—')}${b.git_commit ? ` · ${esc(b.git_commit.slice(0, 7))}` : ''}</td>
        <td class="xs">${esc(b.triggered_by)} <span class="muted">(${esc(b.trigger_source)})</span></td>
        <td class="mono xs">${fmtDuration(b.duration_ms)}</td>
        <td class="xs muted">${fmtRelTime(b.created_at)}</td>
        <td class="right"><button class="btn ghost xs">日志</button></td>
      </tr>`).join('');
    $$('tr[data-bid]', tbody).forEach((tr) => {
      tr.onclick = () => {
        const b = list.find((x) => x.id === tr.dataset.bid);
        if (b) openLog({ buildId: b.id, jobId: b.job_id, jobName: b.job_name, buildNumber: b.build_number, status: b.status });
      };
    });
  }

  // Immersive Log Terminal
  function openLog({ buildId, jobId, jobName, buildNumber, status }) {
    closeLog(true);
    state.log.buildId = buildId;
    state.log.jobId = jobId;
    state.log.jobName = jobName || 'build';
    state.log.buildNumber = buildNumber;
    state.log.status = status || 'running';
    state.log.lines = [];
    state.log.startedAtMs = Date.now();

    $('#log-title').textContent = `${state.log.jobName}${buildNumber ? ` #${buildNumber}` : ''}`;
    $('#log-meta').textContent = '';
    $('#log-status').textContent = statusLabel(state.log.status);
    $('#log-status').className = `status-pill ${state.log.status}`;
    $('#log-output').innerHTML = '<div class="log-empty">正在连接日志流...</div>';
    $('#log-line-count').textContent = '0 行';
    $('#log-match-count').textContent = '';
    $('#btn-cancel-build').classList.toggle('hidden', !['running', 'queued'].includes(state.log.status));
    $('#btn-rerun-build').classList.toggle('hidden', !jobId);
    $('#log-modal').classList.remove('hidden');

    api(`/api/builds/${buildId}`).then((b) => {
      if (state.log.buildId !== buildId) return;
      state.log.jobId = b.job_id;
      state.log.jobName = b.job_name;
      state.log.buildNumber = b.build_number;
      state.log.status = b.status;
      $('#log-title').textContent = `${b.job_name} #${b.build_number}`;
      const meta = [b.git_branch, b.git_commit?.slice(0, 7), b.triggered_by, b.duration_ms != null ? fmtDuration(b.duration_ms) : null].filter(Boolean);
      $('#log-meta').textContent = meta.join(' · ');
      $('#log-status').textContent = statusLabel(b.status);
      $('#log-status').className = `status-pill ${b.status}`;
      $('#btn-cancel-build').classList.toggle('hidden', !['running', 'queued'].includes(b.status));
      $('#btn-rerun-build').classList.remove('hidden');
    }).catch(() => {});

    const url = `/api/builds/${buildId}/events?token=${encodeURIComponent(state.token)}`;
    const es = new EventSource(url);
    state.log.es = es;
    let firstChunk = true;

    es.onmessage = (ev) => {
      if (state.log.buildId !== buildId) return;
      const msg = JSON.parse(ev.data);
      if (msg.type === 'line') {
        if (firstChunk) {
          firstChunk = false;
          $('#log-output').innerHTML = '';
        }
        appendLogLine(msg.seq + 1, msg.text);
      } else if (msg.type === 'done') {
        state.log.status = msg.status;
        $('#log-status').textContent = `${statusLabel(msg.status)} · ${fmtDuration(msg.duration_ms)}`;
        $('#log-status').className = `status-pill ${msg.status}`;
        $('#btn-cancel-build').classList.add('hidden');
        if (firstChunk) renderLogLines();
        es.close();
        state.log.es = null;
        refreshCore();
      }
    };

    es.onerror = async () => {
      es.close();
      state.log.es = null;
      if (!state.log.lines.length) {
        try {
          const txt = await apiText(`/api/builds/${buildId}/log`);
          state.log.lines = txt.split('\n').map((t, i) => ({ n: i + 1, raw: t, plain: stripAnsi(t) }));
          renderLogLines();
        } catch (_) {
          $('#log-output').innerHTML = '<div class="log-empty">暂时无法加载日志</div>';
        }
      }
      $('#btn-cancel-build').classList.add('hidden');
    };
  }

  function appendLogLine(lineNo, raw) {
    const plain = stripAnsi(raw);
    const entry = { n: lineNo, raw, plain };
    state.log.lines.push(entry);
    $('#log-line-count').textContent = `${state.log.lines.length} 行`;

    const q = state.log.search.trim().toLowerCase();
    const matchesQ = !q || plain.toLowerCase().includes(q);
    const cls = classifyLine(plain);
    const matchesErr = !state.log.onlyErrors || cls === 'is-error';

    if (matchesQ && matchesErr) {
      const wrap = $('#log-output');
      const div = document.createElement('div');
      div.className = `log-line ${cls}`;
      div.innerHTML = `<span class="log-ln">${entry.n}</span><span class="log-txt">${ansiToHtml(raw, state.log.search.trim())}</span>`;
      wrap.appendChild(div);
      if (state.log.autoscroll) wrap.scrollTop = wrap.scrollHeight;
    }
  }

  function renderLogLines() {
    const wrap = $('#log-output');
    const q = state.log.search.trim();
    const qLow = q.toLowerCase();
    const matched = state.log.lines.filter((entry) => {
      if (qLow && !entry.plain.toLowerCase().includes(qLow)) return false;
      if (state.log.onlyErrors && classifyLine(entry.plain) !== 'is-error') return false;
      return true;
    });
    $('#log-line-count').textContent = `${state.log.lines.length} 行`;
    $('#log-match-count').textContent = (q || state.log.onlyErrors) ? `${matched.length} 匹配` : '';

    if (!matched.length) {
      wrap.innerHTML = `<div class="log-empty">${state.log.lines.length ? '当前筛选条件下无匹配日志行' : '暂无日志输出'}</div>`;
      return;
    }
    wrap.innerHTML = matched.map((entry) => {
      const cls = classifyLine(entry.plain);
      return `<div class="log-line ${cls}"><span class="log-ln">${entry.n}</span><span class="log-txt">${ansiToHtml(entry.raw, q)}</span></div>`;
    }).join('');
    if (state.log.autoscroll) wrap.scrollTop = wrap.scrollHeight;
  }

  function closeLog(keepOpen = false) {
    if (state.log.es) { state.log.es.close(); state.log.es = null; }
    if (!keepOpen) {
      state.log.buildId = null;
      $('#log-panel').classList.remove('fullscreen');
      $('#log-modal').classList.add('hidden');
    }
  }

  // SSH Targets
  async function loadSshTargets() {
    try {
      state.sshTargets = await api('/api/admin/ssh-targets');
      renderSshTargets();
    } catch (err) {
      toast(err.message, 'err');
    }
  }

  function renderSshTargets() {
    const tbody = $('#ssh-tbody');
    if (!state.sshTargets.length) {
      tbody.innerHTML = '<tr><td colspan="7" class="muted" style="text-align:center;padding:28px">暂无 SSH 发布目标</td></tr>';
      return;
    }
    tbody.innerHTML = state.sshTargets.map((t) => `
      <tr>
        <td style="font-weight:600;color:var(--text)">${esc(t.name)}</td>
        <td class="mono">${esc(t.host)}</td>
        <td class="mono">${t.port}</td>
        <td class="mono">${esc(t.username)}</td>
        <td class="mono xs">${esc(t.key_path || '—')}</td>
        <td class="mono xs">${esc(t.remote_dir || '—')}</td>
        <td class="right"><button class="btn danger xs" data-del-ssh="${t.id}">删除</button></td>
      </tr>`).join('');
    $$('[data-del-ssh]', tbody).forEach((btn) => {
      btn.onclick = async () => {
        if (!(await uiConfirm('确认删除该 SSH 目标？', '删除 SSH 目标'))) return;
        try {
          await api(`/api/admin/ssh-targets/${btn.dataset.delSsh}`, { method: 'DELETE' });
          toast('已删除 SSH 目标', 'ok');
          loadSshTargets();
        } catch (err) { toast(err.message, 'err'); }
      };
    });
  }

  // Users & RBAC Roles
  async function loadUsersAndRoles() {
    try {
      const [users, roles] = await Promise.all([api('/api/admin/users'), api('/api/admin/roles')]);
      state.users = users;
      state.roles = roles;
      renderUsersAndRoles();
    } catch (err) {
      toast(err.message, 'err');
    }
  }

  function countPatternMatches(pattern) {
    if (!pattern) return 0;
    if (pattern === '*' || pattern === '.*') return state.jobs.length;
    try {
      const re = new RegExp(pattern);
      return state.jobs.filter((x) => re.test(x.job.name)).length;
    } catch (_) {
      return '无效正则';
    }
  }

  function renderUsersAndRoles() {
    const ut = $('#users-tbody');
    ut.innerHTML = state.users.map((u) => `
      <tr>
        <td style="font-weight:600;color:var(--text)">${esc(u.username)}</td>
        <td><span class="meta-chip">${esc(u.role)}</span></td>
        <td class="xs">${(u.access_roles || []).map((r) => `<span class="meta-chip">${esc(r)}</span>`).join(' ') || '—'}</td>
        <td><span class="status-pill ${u.disabled ? 'disabled' : 'success'}">${u.disabled ? '禁用' : '正常'}</span></td>
        <td class="right">
          <div class="row-actions">
            <button class="btn ghost xs" data-edit-user="${u.id}">编辑</button>
            <button class="btn danger xs" data-del-user="${u.id}">删除</button>
          </div>
        </td>
      </tr>`).join('') || '<tr><td colspan="5" class="muted" style="text-align:center;padding:24px">暂无用户</td></tr>';

    $$('[data-edit-user]', ut).forEach((btn) => {
      btn.onclick = () => openUserModal(state.users.find((u) => u.id === btn.dataset.editUser));
    });
    $$('[data-del-user]', ut).forEach((btn) => {
      btn.onclick = async () => {
        if (!(await uiConfirm('确认删除该用户？该操作不可恢复。', '删除用户'))) return;
        try {
          await api(`/api/admin/users/${btn.dataset.delUser}`, { method: 'DELETE' });
          toast('用户已删除', 'ok');
          loadUsersAndRoles();
        } catch (err) { toast(err.message, 'err'); }
      };
    });

    const rt = $('#roles-tbody');
    rt.innerHTML = state.roles.map((r) => {
      const perms = [r.can_build ? '构建' : '', r.can_cancel ? '取消' : '', r.can_edit ? '编辑' : ''].filter(Boolean).join('/') || '只读';
      return `
        <tr>
          <td style="font-weight:600;color:var(--text)">${esc(r.name)}</td>
          <td class="mono xs">${esc(r.job_pattern)}</td>
          <td class="xs">${esc(perms)}</td>
          <td class="mono xs">${countPatternMatches(r.job_pattern)}</td>
          <td class="right"><button class="btn ghost xs" data-edit-role="${esc(r.name)}">编辑</button></td>
        </tr>`;
    }).join('') || '<tr><td colspan="5" class="muted" style="text-align:center;padding:24px">暂无角色规则</td></tr>';

    $$('[data-edit-role]', rt).forEach((btn) => {
      btn.onclick = () => openRoleModal(state.roles.find((r) => r.name === btn.dataset.editRole));
    });
  }

  function openUserModal(user = null) {
    state.editingUserId = user ? user.id : null;
    $('#user-modal-title').textContent = user ? `编辑用户 · ${user.username}` : '新建用户';
    $('#u-username').value = user ? user.username : '';
    $('#u-username').disabled = !!user;
    $('#u-password').value = '';
    $('#u-password').required = !user;
    $('#u-pass-label').textContent = user ? '重置密码（留空不修改）' : '密码 *';
    $('#u-role').value = user ? user.role : 'user';
    $('#u-enabled').checked = user ? !user.disabled : true;
    $('#u-access-roles').value = user ? (user.access_roles || []).join(', ') : '';
    $('#user-modal').classList.remove('hidden');
  }

  function openRoleModal(role = null) {
    $('#r-name').value = role ? role.name : '';
    $('#r-pattern').value = role ? role.job_pattern : '.*';
    $('#r-can-build').checked = role ? !!role.can_build : true;
    $('#r-can-cancel').checked = role ? !!role.can_cancel : true;
    $('#r-can-edit').checked = role ? !!role.can_edit : false;
    updateRolePreview();
    $('#role-modal').classList.remove('hidden');
  }

  function updateRolePreview() {
    const p = $('#r-pattern').value.trim();
    const res = countPatternMatches(p);
    $('#r-preview').textContent = typeof res === 'number' ? `当前正则匹配 ${res} / ${state.jobs.length} 个任务` : res;
  }

  // Settings / Notify Channels / WeChat / Import
  async function loadSettingsPage() {
    try {
      const [cfg, channels] = await Promise.all([api('/api/admin/wechat'), api('/api/admin/notify-channels')]);
      $('#wx-enabled').checked = !!cfg.enabled;
      $('#wx-webhook').value = cfg.default_webhook || '';
      $('#wx-base-url').value = cfg.public_base_url || window.location.origin;
      state.notifyChannels = channels;
      renderNotifyChannels();
    } catch (err) {
      toast(err.message, 'err');
    }
  }

  function renderNotifyChannels() {
    const tbody = $('#notify-tbody');
    if (!state.notifyChannels.length) {
      tbody.innerHTML = '<tr><td colspan="6" class="muted" style="text-align:center;padding:24px">暂无通知渠道，点击右上角「+ 添加通知渠道」配置企微群机器人或通用 Webhook</td></tr>';
      return;
    }
    tbody.innerHTML = state.notifyChannels.map((c) => `
      <tr>
        <td style="font-weight:600;color:var(--text)">${esc(c.name)}</td>
        <td><span class="meta-chip">${esc(c.kind)}</span></td>
        <td class="mono xs table-desc" title="${esc(c.webhook_url)}">${esc(c.webhook_url)}</td>
        <td>${c.is_default ? '<span class="status-pill running">默认</span>' : '<span class="muted xs">—</span>'}</td>
        <td><span class="status-pill ${c.enabled ? 'success' : 'disabled'}">${c.enabled ? '启用' : '停用'}</span></td>
        <td class="right">
          <div class="row-actions">
            <button class="btn ghost xs" data-test-ch="${c.id}">测试</button>
            <button class="btn ghost xs" data-edit-ch="${c.id}">编辑</button>
            <button class="btn danger xs" data-del-ch="${c.id}">删除</button>
          </div>
        </td>
      </tr>`).join('');

    $$('[data-test-ch]', tbody).forEach((btn) => {
      btn.onclick = async () => {
        btn.disabled = true;
        try {
          await api(`/api/admin/notify-channels/${btn.dataset.testCh}/test`, { method: 'POST' });
          toast('测试消息已发送', 'ok');
        } catch (err) { toast(err.message, 'err'); }
        finally { btn.disabled = false; }
      };
    });
    $$('[data-edit-ch]', tbody).forEach((btn) => {
      btn.onclick = () => openNotifyModal(state.notifyChannels.find((c) => c.id === btn.dataset.editCh));
    });
    $$('[data-del-ch]', tbody).forEach((btn) => {
      btn.onclick = async () => {
        if (!(await uiConfirm('确认删除该通知渠道？', '删除渠道'))) return;
        try {
          await api(`/api/admin/notify-channels/${btn.dataset.delCh}`, { method: 'DELETE' });
          toast('通知渠道已删除', 'ok');
          loadSettingsPage();
        } catch (err) { toast(err.message, 'err'); }
      };
    });
  }

  function openNotifyModal(ch = null) {
    state.editingChannelId = ch ? ch.id : null;
    $('#notify-modal-title').textContent = ch ? `编辑渠道 · ${ch.name}` : '添加通知渠道';
    $('#nc-name').value = ch ? ch.name : '';
    $('#nc-kind').value = ch ? ch.kind : 'wechat';
    $('#nc-url').value = ch ? ch.webhook_url : '';
    $('#nc-enabled').checked = ch ? !!ch.enabled : true;
    $('#nc-default').checked = ch ? !!ch.is_default : false;
    $('#notify-modal').classList.remove('hidden');
  }

  // Event bindings
  $('#login-form').onsubmit = async (e) => {
    e.preventDefault();
    $('#login-err').textContent = '';
    const btn = $('#login-submit');
    btn.disabled = true;
    try {
      const data = await api('/api/auth/login', {
        method: 'POST',
        body: JSON.stringify({ username: $('#login-user').value.trim(), password: $('#login-pass').value }),
      });
      saveAuth(data);
      showAuth();
    } catch (err) {
      $('#login-err').textContent = err.message;
    } finally {
      btn.disabled = false;
    }
  };

  $$('.nav-item').forEach((btn) => { btn.onclick = () => navigate(btn.dataset.page); });
  $('#btn-toggle-admin-nav').onclick = () => setAdminNavOpen(!state.adminNavOpen);
  $('#btn-manage-views').onclick = () => openViewsDrawer();
  $('#btn-batch-select-all').onclick = () => {
    const boxes = $$('[data-batch-job]', $('#batch-jobs-list'));
    const allChecked = boxes.length && boxes.every((b) => b.checked);
    boxes.forEach((b) => { b.checked = !allChecked; });
    $('#batch-selected-count').textContent = `已选 ${$$('[data-batch-job]:checked', $('#batch-jobs-list')).length} 个`;
  };
  $('#btn-batch-move').onclick = async () => {
    const view_name = $('#batch-target-view').value.trim();
    const job_ids = $$('[data-batch-job]:checked', $('#batch-jobs-list')).map((b) => b.dataset.batchJob);
    if (!view_name) return toast('请输入目标视图名称', 'err');
    if (!job_ids.length) return toast('请先勾选至少一个任务', 'err');
    try {
      const res = await api('/api/admin/jobs/batch-view', { method: 'POST', body: JSON.stringify({ job_ids, view_name }) });
      toast(`已移动 ${res.updated} 个任务到「${view_name}」`, 'ok');
      await refreshCore();
      openViewsDrawer();
    } catch (err) { toast(err.message, 'err'); }
  };
  $('#btn-new-channel').onclick = () => openNotifyModal(null);
  $('#notify-form').onsubmit = async (e) => {
    e.preventDefault();
    const payload = {
      name: $('#nc-name').value.trim(),
      kind: $('#nc-kind').value,
      webhook_url: $('#nc-url').value.trim(),
      enabled: $('#nc-enabled').checked,
      is_default: $('#nc-default').checked,
    };
    try {
      if (state.editingChannelId) {
        await api(`/api/admin/notify-channels/${state.editingChannelId}`, { method: 'PUT', body: JSON.stringify(payload) });
        toast('通知渠道已更新', 'ok');
      } else {
        await api('/api/admin/notify-channels', { method: 'POST', body: JSON.stringify(payload) });
        toast('通知渠道已添加', 'ok');
      }
      $('#notify-modal').classList.add('hidden');
      loadSettingsPage();
    } catch (err) { toast(err.message, 'err'); }
  };
  $('#btn-mobile-menu').onclick = () => $('#sidebar').classList.toggle('open');
  $('#btn-logout').onclick = () => logout(false);
  $('#btn-refresh').onclick = () => { refreshAll(); toast('已刷新'); };
  $('#btn-new-job').onclick = () => openJobDrawer(null);
  $('#btn-add-param').onclick = () => $('#job-params-list').appendChild(renderParamEditorRow());
  $('#btn-delete-job').onclick = deleteCurrentJob;
  $('#job-form').onsubmit = saveJob;
  $('#build-form').onsubmit = submitBuildTrigger;

  $('#global-search').oninput = (e) => {
    state.search = e.target.value;
    if (state.page === 'pipelines') renderJobs();
    if (state.page === 'activity') renderActivity();
  };
  $('#status-filter').onchange = (e) => { state.statusFilter = e.target.value; renderJobs(); };
  $('#activity-status-filter').onchange = (e) => { state.activityFilter = e.target.value; renderActivity(); };
  $$('[data-layout]').forEach((b) => { b.onclick = () => setLayout(b.dataset.layout); });

  $$('[data-close]').forEach((btn) => {
    btn.onclick = () => {
      const target = btn.dataset.close;
      if (target === 'job-drawer') requestCloseJobDrawer();
      else $(`#${target}`).classList.add('hidden');
    };
  });
  // Only allow backdrop-click close for read-only history drawer;
  // editing drawers/modals never close on accidental outside clicks.
  $('#history-drawer')?.addEventListener('click', (e) => {
    if (e.target.id === 'history-drawer') $('#history-drawer').classList.add('hidden');
  });

  // Log terminal controls
  $('#btn-close-log').onclick = () => closeLog(false);
  $('#btn-log-fullscreen').onclick = () => $('#log-panel').classList.toggle('fullscreen');
  $('#log-search-input').oninput = (e) => { state.log.search = e.target.value; renderLogLines(); };
  $('#log-only-errors').onchange = (e) => { state.log.onlyErrors = e.target.checked; renderLogLines(); };
  $('#log-autoscroll').onchange = (e) => { state.log.autoscroll = e.target.checked; };
  $('#btn-copy-log').onclick = async () => {
    const text = state.log.lines.map((l) => l.plain).join('\n');
    try {
      await navigator.clipboard.writeText(text);
      toast('日志已复制到剪贴板', 'ok');
    } catch (_) {
      toast('复制失败，请使用下载功能', 'err');
    }
  };
  $('#btn-download-log').onclick = () => {
    const text = state.log.lines.map((l) => l.plain).join('\n');
    const blob = new Blob([text], { type: 'text/plain;charset=utf-8' });
    const a = document.createElement('a');
    a.href = URL.createObjectURL(blob);
    a.download = `${state.log.jobName}-${state.log.buildNumber || 'build'}.log`;
    a.click();
    URL.revokeObjectURL(a.href);
  };
  $('#btn-cancel-build').onclick = async () => {
    if (!state.log.buildId) return;
    try {
      await api(`/api/builds/${state.log.buildId}/cancel`, { method: 'POST' });
      toast('已发送取消请求', 'ok');
    } catch (err) { toast(err.message, 'err'); }
  };
  $('#btn-rerun-build').onclick = () => {
    const item = state.jobs.find((x) => x.job.id === state.log.jobId);
    if (item) {
      closeLog(false);
      openBuildTrigger(item.job);
    }
  };

  // Admin modals & forms
  $('#btn-new-ssh').onclick = () => { $('#ssh-form').reset(); $('#ssh-modal').classList.remove('hidden'); };
  $('#ssh-form').onsubmit = async (e) => {
    e.preventDefault();
    const f = e.target;
    try {
      await api('/api/admin/ssh-targets', {
        method: 'POST',
        body: JSON.stringify({
          name: f.name.value.trim(),
          host: f.host.value.trim(),
          port: Number(f.port.value || 22),
          username: f.username.value.trim() || 'root',
          key_path: f.key_path.value.trim() || null,
          remote_dir: f.remote_dir.value.trim(),
        }),
      });
      $('#ssh-modal').classList.add('hidden');
      toast('SSH 目标已添加', 'ok');
      loadSshTargets();
    } catch (err) { toast(err.message, 'err'); }
  };

  $('#btn-new-user').onclick = () => openUserModal(null);
  $('#user-form').onsubmit = async (e) => {
    e.preventDefault();
    const access_roles = $('#u-access-roles').value.split(',').map((s) => s.trim()).filter(Boolean);
    const pw = $('#u-password').value;
    try {
      if (state.editingUserId) {
        const body = { role: $('#u-role').value, access_roles, disabled: !$('#u-enabled').checked };
        if (pw) body.password = pw;
        await api(`/api/admin/users/${state.editingUserId}`, { method: 'PUT', body: JSON.stringify(body) });
        toast('用户已更新', 'ok');
      } else {
        await api('/api/admin/users', {
          method: 'POST',
          body: JSON.stringify({ username: $('#u-username').value.trim(), password: pw, role: $('#u-role').value, access_roles }),
        });
        toast('用户已创建', 'ok');
      }
      $('#user-modal').classList.add('hidden');
      loadUsersAndRoles();
    } catch (err) { toast(err.message, 'err'); }
  };

  $('#btn-new-role').onclick = () => openRoleModal(null);
  $('#r-pattern').oninput = updateRolePreview;
  $('#role-form').onsubmit = async (e) => {
    e.preventDefault();
    try {
      await api('/api/admin/roles', {
        method: 'PUT',
        body: JSON.stringify({
          name: $('#r-name').value.trim(),
          job_pattern: $('#r-pattern').value.trim(),
          can_build: $('#r-can-build').checked,
          can_cancel: $('#r-can-cancel').checked,
          can_edit: $('#r-can-edit').checked,
        }),
      });
      $('#role-modal').classList.add('hidden');
      toast('RBAC 角色已保存', 'ok');
      loadUsersAndRoles();
    } catch (err) { toast(err.message, 'err'); }
  };

  $('#wechat-form').onsubmit = async (e) => {
    e.preventDefault();
    try {
      await api('/api/admin/wechat', {
        method: 'PUT',
        body: JSON.stringify({
          enabled: $('#wx-enabled').checked,
          default_webhook: $('#wx-webhook').value.trim(),
          public_base_url: $('#wx-base-url').value.trim(),
        }),
      });
      toast('企业微信通知配置已保存', 'ok');
    } catch (err) { toast(err.message, 'err'); }
  };

  $('#import-form').onsubmit = async (e) => {
    e.preventDefault();
    const out = $('#import-result');
    out.classList.remove('hidden');
    out.textContent = '正在扫描并导入 Jenkins 任务...';
    try {
      const res = await api('/api/admin/import-jenkins', {
        method: 'POST',
        body: JSON.stringify({ jenkins_home: $('#import-path').value.trim(), overwrite: $('#import-overwrite').checked }),
      });
      out.innerHTML = `
        <div><strong>导入完成：</strong>成功 <span style="color:var(--ok-text)">${res.imported.length}</span> · 跳过 ${res.skipped.length} · 错误 <span style="color:var(--err-text)">${res.errors.length}</span></div>
        ${res.errors.length ? `<div class="muted xs mono">${esc(res.errors.join('\n'))}</div>` : ''}`;
      toast(`导入完成：${res.imported.length} 个任务`, 'ok');
      refreshCore();
    } catch (err) {
      out.textContent = `导入失败：${err.message}`;
      toast(err.message, 'err');
    }
  };

  $('#btn-change-pw').onclick = () => { $('#pw-form').reset(); $('#pw-modal').classList.remove('hidden'); };
  $('#pw-form').onsubmit = async (e) => {
    e.preventDefault();
    try {
      await api('/api/auth/password', {
        method: 'POST',
        body: JSON.stringify({ current_password: $('#pw-old').value, new_password: $('#pw-new').value }),
      });
      $('#pw-modal').classList.add('hidden');
      toast('密码已更新', 'ok');
    } catch (err) { toast(err.message, 'err'); }
  };

  // Keyboard shortcuts
  document.addEventListener('keydown', (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      if (state.token) $('#global-search').focus();
    } else if (e.key === 'Escape') {
      if (!$('#confirm-modal').classList.contains('hidden')) $('#confirm-cancel').click();
      else if (!$('#log-modal').classList.contains('hidden')) closeLog(false);
      else if (!$('#job-drawer').classList.contains('hidden')) requestCloseJobDrawer();
      else if (!$('#history-drawer').classList.contains('hidden')) $('#history-drawer').classList.add('hidden');
      else if (!$('#build-modal').classList.contains('hidden')) $('#build-modal').classList.add('hidden');
    }
  });

  showAuth();
})();
